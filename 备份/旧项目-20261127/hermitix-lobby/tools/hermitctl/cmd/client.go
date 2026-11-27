package cmd

import (
	"fmt"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// Client 启动最新 dist 客户端（独立进程）。--wait：再等 12s 验证存活 + WER 无新增。
func Client(args []string) int {
	latest, err := latestClientDir()
	if err != nil {
		fmt.Println("[client]", err)
		return 1
	}
	exe := filepath.Join(latest, "client", "hermitix-lobby.exe")
	fmt.Println("[client] 启动", exe)
	cmd := exec.Command(exe)
	cmd.Dir = filepath.Join(latest, "client")
	if err := cmd.Start(); err != nil {
		fmt.Println("[client] 启动失败：", err)
		return 1
	}
	fmt.Println("[client] 已启动 pid=", cmd.Process.Pid)

	wait := false
	for _, a := range args {
		if a == "--wait" {
			wait = true
		}
	}
	if !wait {
		return 0
	}
	before := werCount()
	time.Sleep(12 * time.Second)
	out, _ := sh("tasklist", "/FI", "IMAGENAME eq hermitix-lobby.exe", "/FO", "CSV", "/NH")
	alive := strings.Contains(out, "hermitix-lobby")
	after := werCount()
	fmt.Printf("[client] 12s 存活=%v WER %d -> %d\n", alive, before, after)
	if !alive || after > before {
		return 1
	}
	return 0
}

func werCount() int {
	out, _ := sh("powershell", "-NoProfile", "-Command",
		"if (Test-Path $env:LOCALAPPDATA\\CrashDumps) { (Get-ChildItem $env:LOCALAPPDATA\\CrashDumps -Filter 'hermitix-lobby.exe.*').Count } else { 0 }")
	out = strings.TrimSpace(out)
	n := 0
	fmt.Sscanf(out, "%d", &n)
	return n
}