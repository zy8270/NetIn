//go:build windows

// Bootstrap only. The UI and panel client run on Compose Desktop.
package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"syscall"
	"unsafe"
)

func alert(text string) {
	msg, _ := syscall.UTF16PtrFromString(text)
	title, _ := syscall.UTF16PtrFromString("NetIn")
	syscall.NewLazyDLL("user32.dll").NewProc("MessageBoxW").Call(0, uintptr(unsafe.Pointer(msg)), uintptr(unsafe.Pointer(title)), 0x30)
}
func main() {
	exe, err := os.Executable()
	if err != nil {
		return
	}
	dir := filepath.Dir(exe)
	admin, _, _ := syscall.NewLazyDLL("shell32.dll").NewProc("IsUserAnAdmin").Call()
	if admin == 0 {
		alert("创建 VPN 虚拟网卡需要管理员权限。请右键 NetIn.exe，选择“以管理员身份运行”。")
		return
	}
	cmd := exec.Command(filepath.Join(dir, "runtime", "bin", "javaw.exe"), "-Dnetin.home="+dir, "-Dfile.encoding=UTF-8", "-cp", filepath.Join(dir, "lib", "*"), "MainKt")
	cmd.Dir = dir
	if err = cmd.Run(); err != nil {
		alert("客户端未能正常运行，请确认已完整解压 NetIn 目录。")
	}
}
