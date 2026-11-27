package cmd

import (
	"fmt"
	"path/filepath"
	"strings"
)

// Smoke 跑 e2e-smoke.ps1 全量冒烟，参数透传（如 -Port 8082）。
func Smoke(args []string) int {
	script := filepath.Join(scriptsDir(), "e2e-smoke.ps1")
	fmt.Println("[smoke]", script, strings.Join(args, " "))
	base := []string{"-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script}
	return runStep("powershell", append(base, args...)...)
}
