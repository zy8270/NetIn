use super::*;
use axum::{body::Body, extract::Query};
use cap_std::fs::OpenOptions;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio_util::io::ReaderStream;

#[derive(Deserialize)]
pub struct FilePath {
    #[serde(default)]
    tree: bool,
    #[serde(default)]
    path: String,
}
pub fn safe(p: &str) -> Result<&str, Error> {
    if p.len() > 4096
        || p.split('/').any(|s| {
            matches!(s, "" | "." | "..")
                || s.contains(['\\', '\0', ':'])
                || s.starts_with(".netin-")
        })
    {
        return Err(bad("路径无效"));
    }
    Ok(p)
}
pub async fn list(State(s): State<App>, Query(q): Query<FilePath>) -> Api {
    let p = if q.path.is_empty() {
        "."
    } else {
        safe(&q.path)?
    };
    if q.tree {
        return Ok(Json(
            android::document(json!({"op":"list","path":q.path})).await?,
        ));
    }
    let mut items = vec![];
    for e in s
        .root
        .read_dir(p)
        .map_err(|_| bad("目录不可用"))?
        .take(5001)
    {
        let e = e.map_err(internal)?;
        let kind = e.file_type().map_err(internal)?;
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        if safe(&name).is_err() {
            continue;
        }
        let m = e.metadata().map_err(internal)?;
        items.push(json!({"name":name,"dir":kind.is_dir(),"size":m.len(),"mime":mime_guess::from_path(&name).first_or_octet_stream().as_ref()}));
    }
    if items.len() > 5000 {
        return Err(bad("目录超过 5000 项，请拆分后重试"));
    }
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
pub struct Op {
    #[serde(default)]
    tree: bool,
    op: String,
    path: String,
    #[serde(default)]
    to: String,
}
pub async fn change(State(s): State<App>, Json(op): Json<Op>) -> Api {
    let p = safe(&op.path)?;
    if op.tree {
        if !matches!(op.op.as_str(), "mkdir" | "rename" | "delete") {
            return Err(forbidden());
        }
        let to = if op.op == "rename" {
            safe(&op.to)?.rsplit('/').next().unwrap()
        } else {
            ""
        };
        return Ok(Json(
            android::document(json!({"op":op.op,"path":p,"to":to})).await?,
        ));
    }
    match op.op.as_str() {
        "mkdir" => s
            .root
            .create_dir(p)
            .map_err(|_| bad("创建失败，目录可能已存在"))?,
        "rename" => {
            let dest = safe(&op.to)?;
            if s.root.symlink_metadata(dest).is_ok() {
                return Err(bad("新名称已存在"));
            }
            s.root.rename(p, &s.root, dest).map_err(internal)?;
        }
        "delete" => {
            let m = s.root.symlink_metadata(p).map_err(internal)?;
            if m.is_dir() {
                s.root.remove_dir(p).map_err(|_| bad("只支持删除空目录"))?
            } else {
                s.root.remove_file(p).map_err(internal)?
            }
        }
        _ => return Err(bad("未知操作")),
    }
    ok()
}
struct Part(App, String);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = self.0.root.remove_file(&self.1);
    }
}
pub async fn upload(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Query(q): Query<FilePath>,
    body: Body,
) -> Api {
    let p = safe(&q.path)?;
    if q.tree {
        let f = android::file("write", p).await?;
        return write_upload(&s, &who, f, body).await;
    }
    if s.root.symlink_metadata(p).is_ok() {
        return Err(bad("文件已存在"));
    }
    let tmp = Part(s.clone(), format!(".netin-{}", auth::secret()));
    let f = s
        .root
        .open_with(&tmp.1, OpenOptions::new().write(true).create_new(true))
        .map_err(internal)?;
    let _ = write_upload(&s, &who, tokio::fs::File::from_std(f.into_std()), body).await?;
    if s.root.symlink_metadata(p).is_ok() {
        return Err(bad("文件已存在"));
    }
    s.root.rename(&tmp.1, &s.root, p).map_err(internal)?;
    ok()
}
fn range(raw: &str, size: u64) -> Option<(u64, u64)> {
    let (l, r) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let end = size.checked_sub(1)?;
    let (start, last) = if l.is_empty() {
        (size.saturating_sub(r.parse().ok()?), end)
    } else {
        (
            l.parse().ok()?,
            if r.is_empty() {
                end
            } else {
                r.parse::<u64>().ok()?.min(end)
            },
        )
    };
    (start <= last).then_some((start, last))
}
pub async fn download(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Query(q): Query<FilePath>,
    h: HeaderMap,
) -> Result<Response, Error> {
    let p = safe(&q.path)?;
    let mut f = if q.tree {
        android::file("read", p).await?
    } else {
        tokio::fs::File::from_std(s.root.open(p).map_err(|_| bad("文件不可用"))?.into_std())
    };
    let m = f.metadata().await.map_err(internal)?;
    if !m.is_file() {
        return Err(bad("文件提供方不支持随机读取"));
    }
    let size = m.len();
    let mut response = Response::builder().header(header::ACCEPT_RANGES, "bytes");
    let count = if let Some(raw) = header_str(&h, "range") {
        let Some((first, last)) = range(raw, size) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response());
        };
        f.seek(SeekFrom::Start(first)).await.map_err(internal)?;
        response = response.status(206).header(
            header::CONTENT_RANGE,
            format!("bytes {first}-{last}/{size}"),
        );
        last - first + 1
    } else {
        size
    };
    let guess = mime_guess::from_path(p).first_or_octet_stream();
    let mime = match guess.as_ref() {
        "video/mp4" | "video/webm" | "video/ogg" | "video/quicktime" | "video/x-matroska"
        | "audio/mpeg" | "audio/flac" | "audio/ogg" | "image/png" | "image/jpeg" | "image/webp"
        | "image/gif" | "text/plain" => guess.as_ref(),
        _ => "application/octet-stream",
    };
    let stream = ReaderStream::with_capacity(f.take(count), 65536)
        .take_while(move |_| std::future::ready(s.live(&who, false)));
    response
        .header(header::CONTENT_LENGTH, count)
        .header(header::CONTENT_TYPE, mime)
        .header(
            header::CONTENT_DISPOSITION,
            if mime == "application/octet-stream" {
                "attachment"
            } else {
                "inline"
            },
        )
        .body(Body::from_stream(stream))
        .map_err(internal)
}
async fn write_upload(s: &App, who: &Session, mut f: tokio::fs::File, body: Body) -> Api {
    let mut stream = body.into_data_stream();
    let mut bytes = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(internal)?;
        bytes += chunk.len() as u64;
        if bytes > 8 * 1024 * 1024 * 1024 {
            return Err(bad("单文件最大 8 GiB"));
        }
        if !s.live(who, true) {
            return Err(forbidden());
        }
        f.write_all(&chunk).await.map_err(internal)?;
    }
    f.flush().await.map_err(internal)?;
    drop(f);
    if !s.live(who, false) {
        return Err(forbidden());
    }
    ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traversal() {
        for p in [
            "", "/etc", "..", "foo/../x", "a\\b", "a//b", "a/./b", ".netin-x",
        ] {
            assert!(safe(p).is_err())
        }
        assert!(safe("照片/合影.jpg").is_ok());
    }
    #[test]
    fn seeking() {
        for (r, answer) in [
            ("bytes=2-5", Some((2, 5))),
            ("bytes=-4", Some((6, 9))),
            ("bytes=3-", Some((3, 9))),
            ("bytes=2-99", Some((2, 9))),
            ("bytes=-0", None),
            ("bytes=10-", None),
            ("bytes=1-0", None),
            ("bytes=1-,4-5", None),
        ] {
            assert_eq!(range(r, 10), answer)
        }
        assert!(range("bytes=0-", 0).is_none());
    }
}
