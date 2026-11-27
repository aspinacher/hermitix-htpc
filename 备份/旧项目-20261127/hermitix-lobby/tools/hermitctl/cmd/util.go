package cmd

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
)

// repoRoot 定位仓库根（从当前目录向上找 .git）。
func repoRoot() string {
	wd, _ := os.Getwd()
	d := wd
	for {
		if st, err := os.Stat(filepath.Join(d, ".git")); err == nil && st.IsDir() {
			return d
		}
		parent := filepath.Dir(d)
		if parent == d {
			return wd
		}
		d = parent
	}
}

func composeFile() string { return filepath.Join(repoRoot(), "deploy", "docker-compose.yml") }
func distDir() string     { return filepath.Join(repoRoot(), "dist") }
func scriptsDir() string  { return filepath.Join(repoRoot(), "scripts") }

// parseVersion 从 "hermitix-lobby-0.1.13[.zip]" 提取数字版本三元组；解析失败返回 false。
func parseVersion(name string) ([3]int, bool) {
	var v [3]int
	s := strings.TrimPrefix(name, "hermitix-lobby-")
	s = strings.TrimSuffix(s, ".zip")
	parts := strings.Split(s, ".")
	if len(parts) == 0 || len(parts) > 3 {
		return v, false
	}
	for i, p := range parts {
		n, err := strconv.Atoi(p)
		if err != nil || n < 0 {
			return v, false
		}
		v[i] = n
	}
	return v, true
}

// versionLess 语义版本比较：a < b 为 true。数字段逐位比较（0.1.9 < 0.1.13），
// 不可解析的版本视为最旧（同类之间按字典序兜底）。
func versionLess(a, b string) bool {
	av, aok := parseVersion(a)
	bv, bok := parseVersion(b)
	if aok && bok {
		for i := 0; i < 3; i++ {
			if av[i] != bv[i] {
				return av[i] < bv[i]
			}
		}
		return false
	}
	if aok != bok {
		return bok
	}
	return a < b
}

// latestClientDir 返回 dist 下语义版本最新的 hermitix-lobby-* 目录。
func latestClientDir() (string, error) {
	entries, err := os.ReadDir(distDir())
	if err != nil {
		return "", fmt.Errorf("读 dist 失败：%w（先跑 scripts/release.ps1 生成产物）", err)
	}
	best := ""
	for _, e := range entries {
		if !e.IsDir() || !strings.HasPrefix(e.Name(), "hermitix-lobby-") {
			continue
		}
		if best == "" || versionLess(best, e.Name()) {
			best = e.Name()
		}
	}
	if best == "" {
		return "", fmt.Errorf("dist 下无 hermitix-lobby-* 版本目录（先跑 scripts/release.ps1）")
	}
	return filepath.Join(distDir(), best), nil
}

// runStep 执行命令并透传输出，返回退出码。
func runStep(name string, args ...string) int {
	cmd := exec.Command(name, args...)
	cmd.Stdout = os.Stdout
	cmd.Stderr = os.Stderr
	cmd.Stdin = os.Stdin
	if err := cmd.Run(); err != nil {
		if ee, ok := err.(*exec.ExitError); ok {
			return ee.ExitCode()
		}
		fmt.Println("执行失败：", err)
		return 1
	}
	return 0
}
// resolveServerHost 返回当前版本服务端（含 /api/admin/games 路由）所在主机名（不含端口）。
// 背景（C4b 排查）：127.0.0.1:8082 可能被 WSL wslrelay 劫持指向旧版实例；
// 判据：未认证 GET /api/admin/games → 401（路由存在）= 新版；404 = 旧版。均失败时回落 localhost。
func resolveServerHost() string {
	host := "localhost"
	for _, cand := range []string{"localhost", lanIP()} {
		if cand == "" {
			continue
		}
		out, _ := sh("powershell", "-NoProfile", "-Command",
			"try { Invoke-WebRequest -UseBasicParsing -Uri 'http://"+cand+":8082/api/admin/games' -TimeoutSec 4 | Out-Null; '200' } catch { if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { '' } }")
		if strings.TrimSpace(out) == "401" {
			return cand
		}
	}
	return host
}

// lanIP 返回本机主用 IPv4（私网段），失败返回空串。
func lanIP() string {
	out, err := sh("powershell", "-NoProfile", "-Command",
		"(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -like '192.168.*' -or $_.IPAddress -like '10.*' -or $_.IPAddress -like '172.*' } | Select-Object -First 1).IPAddress")
	if err != nil {
		return ""
	}
	return strings.TrimSpace(out)
}
