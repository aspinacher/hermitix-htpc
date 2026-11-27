package cmd

import (
	"fmt"
	"os/exec"
	"strings"
)

func sh(name string, args ...string) (string, error) {
	out, err := exec.Command(name, args...).CombinedOutput()
	return strings.TrimSpace(string(out)), err
}

// Status 一览：Docker 栈 / healthz / 版本 / 客户端进程 / WER 崩溃数。
func Status() int {
	fmt.Println("== Docker 栈 ==")
	out, _ := sh("docker", "ps", "--filter", "name=hermitix-lobby", "--format", "{{.Names}} | {{.Status}}")
	if out == "" {
		fmt.Println("（无运行容器）")
	} else {
		fmt.Println(out)
	}

	fmt.Println("== 服务端 ==")
	out, err := sh("powershell", "-NoProfile", "-Command",
		"try { (Invoke-RestMethod http://localhost:8082/api/meta/version | ConvertTo-Json -Compress) } catch { 'DOWN: ' + $_.Exception.Message }")
	fmt.Println(out)
	_ = err

	fmt.Println("== 客户端进程 ==")
	out, _ = sh("tasklist", "/FI", "IMAGENAME eq hermitix-lobby.exe", "/FO", "CSV", "/NH")
	if strings.Contains(out, "hermitix-lobby") {
		fmt.Println("运行中：", firstLine(out))
	} else {
		fmt.Println("（未运行）")
	}

	fmt.Println("== WER 崩溃转储数 ==")
	out, _ = sh("powershell", "-NoProfile", "-Command",
		"if (Test-Path $env:LOCALAPPDATA\\CrashDumps) { (Get-ChildItem $env:LOCALAPPDATA\\CrashDumps -Filter 'hermitix-lobby.exe.*').Count } else { 0 }")
	fmt.Println(out)
	return 0
}

func firstLine(s string) string {
	for _, l := range strings.Split(s, "\n") {
		if strings.TrimSpace(l) != "" {
			return strings.TrimSpace(l)
		}
	}
	return ""
}