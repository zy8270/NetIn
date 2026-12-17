// A loopback test client using the same VLESS library as sing-box 1.12.12.
package main

import (
	"context"
	"io"
	"net"
	"net/http"
	"os"
	"time"

	"github.com/coder/websocket"
	"github.com/sagernet/sing-vmess/vless"
	M "github.com/sagernet/sing/common/metadata"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	ctx, cancel := context.WithTimeout(context.Background(), 6*time.Second)
	defer cancel()
	client, err := vless.NewClient(os.Args[2], "", nil)
	must(err)
	dst := M.ParseSocksaddr("192.168.77.9:4444")
	for _, udp := range []bool{false, true} {
		ws, _, err := websocket.Dial(ctx, "ws://127.0.0.1:"+os.Args[1]+"/api/vpn/ws", &websocket.DialOptions{
			HTTPHeader: http.Header{"Cookie": []string{"test=session"}},
			HTTPClient: &http.Client{Transport: &http.Transport{}},
		})
		must(err)
		raw := websocket.NetConn(ctx, ws, websocket.MessageBinary)
		var conn net.Conn
		if udp {
			conn, err = client.DialEarlyPacketConn(raw, dst)
		} else {
			conn, err = client.DialEarlyConn(raw, dst)
		}
		must(err)
		_, err = conn.Write([]byte("netin"))
		must(err)
		b := make([]byte, 5)
		_, err = io.ReadFull(conn, b)
		must(err)
		if string(b) != "netin" {
			panic("bad echo")
		}
		ws.CloseNow()
	}
}
