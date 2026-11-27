package cmd

import (
	"fmt"
	"time"
)

// Deploy 起 mysql+server 栈并等 healthz。
// mysql 就绪由 compose healthcheck + depends_on: service_healthy 保证，这里只等应用层 healthz。
func Deploy() int {
	// C4b 探活甄别：127.0.0.1 可能被 WSL wslrelay 劫持指向旧版服务端，优先锁定当前版容器
	serverBase := resolveServerHost()
	fmt.Println("[deploy] docker compose up -d --build server ...")
	if code := runStep("docker-compose", "-f", composeFile(), "up", "-d", "--build", "server"); code != 0 {
		return code
	}
	fmt.Println("[deploy] 等待 healthz ...")
	for i := 1; i <= 20; i++ {
		out, _ := sh("powershell", "-NoProfile", "-Command",
			"try { (Invoke-WebRequest -UseBasicParsing "+serverBase+":8082/healthz -TimeoutSec 3).StatusCode } catch { '' }")
		if out == "200" {
			fmt.Printf("[deploy] healthz 200（第 %d 次探测）\n", i)
			return 0
		}
		time.Sleep(3 * time.Second)
	}
	fmt.Println("[deploy] healthz 超时（docker logs hermitix-lobby-server 查日志；compose up 失败会先报错）")
	return 1
}