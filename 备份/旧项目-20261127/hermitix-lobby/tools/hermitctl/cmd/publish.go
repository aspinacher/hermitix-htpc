package cmd

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"strings"
	"time"
)

// Publish 发布包制品到服务端目录（T-E7-03）：登录 → ensure 包 → 建 release → PUT artifact。
// 用法: hermitctl publish -base http://localhost:8082 -user admin -pass xx -file X.zip
//       -name RetroArch -kind emulator -license GPL-3.0 -version 1.21 -channel stable
//       -os windows -arch x64 -format zip [-min-app-version 0.1.15]
func Publish(args []string) int {
	fs := flag.NewFlagSet("publish", flag.ContinueOnError)
	base := fs.String("base", "http://localhost:8082", "服务端 base URL")
	user := fs.String("user", os.Getenv("HERMIT_PUBLISH_USER"), "管理员用户名")
	pass := fs.String("pass", os.Getenv("HERMIT_PUBLISH_PASS"), "管理员密码")
	file := fs.String("file", "", "制品文件路径")
	name := fs.String("name", "", "包名（幂等键）")
	kind := fs.String("kind", "emulator", "包类型")
	license := fs.String("license", "", "许可证")
	version := fs.String("version", "", "版本")
	channel := fs.String("channel", "stable", "渠道")
	osFlag := fs.String("os", "windows", "目标 OS")
	arch := fs.String("arch", "x64", "目标架构")
	format := fs.String("format", "zip", "制品格式")
	minApp := fs.String("min-app-version", "", "最低客户端版本")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	if *file == "" || *name == "" || *version == "" {
		fmt.Println("[publish] -file/-name/-version 必填")
		return 2
	}
	data, err := os.ReadFile(*file)
	if err != nil {
		fmt.Println("[publish] 读文件失败:", err)
		return 1
	}
	sum := sha256.Sum256(data)
	sha := hex.EncodeToString(sum[:])
	client := &http.Client{Timeout: 10 * time.Minute}

	// 1. login
	loginBody, _ := json.Marshal(map[string]string{"username": *user, "password": *pass})
	resp, err := client.Post(*base+"/api/auth/login", "application/json", bytes.NewReader(loginBody))
	if err != nil {
		fmt.Println("[publish] 登录失败:", err)
		return 1
	}
	defer resp.Body.Close()
	var lr struct {
		TokenPair struct {
			AccessToken string `json:"accessToken"`
		} `json:"tokenPair"`
	}
	b, _ := io.ReadAll(resp.Body)
	if resp.StatusCode != 200 {
		fmt.Println("[publish] 登录失败:", resp.StatusCode, string(b))
		return 1
	}
	_ = json.Unmarshal(b, &lr)
	tok := lr.TokenPair.AccessToken
	if tok == "" {
		fmt.Println("[publish] 登录响应无 accessToken")
		return 1
	}

	doJSON := func(method, path string, body any) (map[string]any, int, error) {
		jb, _ := json.Marshal(body)
		req, _ := http.NewRequest(method, *base+path, bytes.NewReader(jb))
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Authorization", "Bearer "+tok)
		r, err := client.Do(req)
		if err != nil {
			return nil, 0, err
		}
		defer r.Body.Close()
		rb, _ := io.ReadAll(r.Body)
		var m map[string]any
		_ = json.Unmarshal(rb, &m)
		return m, r.StatusCode, nil
	}

	// 2. ensure package
	serverFile := strings.ReplaceAll(strings.ReplaceAll(*file, "\\", "/"), " ", "_")
	seg := serverFile[strings.LastIndex(serverFile, "/")+1:]
	pm, code, err := doJSON("POST", "/api/admin/packages", map[string]string{"name": *name, "kind": *kind, "license": *license})
	if err != nil || code != 200 {
		fmt.Println("[publish] 建包失败:", code, err)
		return 1
	}
	pid, _ := pm["id"].(string)
	fmt.Println("[publish] package:", pid)

	// 3. ensure release
	rm, code, err := doJSON("POST", "/api/admin/packages/"+pid+"/releases", map[string]string{
		"version": *version, "channel": *channel, "os": *osFlag, "arch": *arch, "format": *format, "minAppVersion": *minApp,
	})
	if err != nil || code != 200 {
		fmt.Println("[publish] 建 release 失败:", code, err)
		return 1
	}
	rid, _ := rm["id"].(string)
	fmt.Println("[publish] release:", rid)

	// 4. PUT artifact
	upURL := *base + "/api/admin/packages/releases/" + rid + "/artifact?sha256=" + sha + "&filename=" + seg
	req, _ := http.NewRequest("PUT", upURL, bytes.NewReader(data))
	req.Header.Set("Authorization", "Bearer "+tok)
	req.Header.Set("Content-Type", "application/octet-stream")
	r, err := client.Do(req)
	if err != nil {
		fmt.Println("[publish] 上传失败:", err)
		return 1
	}
	defer r.Body.Close()
	rb, _ := io.ReadAll(r.Body)
	if r.StatusCode != 200 {
		fmt.Println("[publish] 上传失败:", r.StatusCode, string(rb))
		return 1
	}
	fmt.Println("[publish] artifact 上传完成 sha256=", sha)
	fmt.Println("[publish] OK release=", rid)
	return 0
}