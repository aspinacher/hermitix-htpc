package com.bb_docs.hermitix.server.discovery;

import java.net.InetAddress;
import java.net.NetworkInterface;
import java.util.Enumeration;
import javax.jmdns.JmDNS;
import javax.jmdns.ServiceInfo;

/// 局域网服务端自动发现（ADR-018 v2）：经 jmDNS 发布 mDNS/DNS-SD。
/// 客户端浏览 _hermitix-lobby._tcp.local. —— SRV 携带对外端口（容器映射场景经 Config 注入）。
/// 防风暴：mDNS 协议内建 known-answer suppression / querier 退避；服务端从不主动广播。
public class MdnsPublisher implements Runnable {
    public static final String SERVICE_TYPE = "_hermitix-lobby._tcp.local.";

    private final int serverPort;
    private final int publicPort;
    private final JmDNS[] holder = new JmDNS[1];
    private volatile Thread worker;

    public MdnsPublisher(int publicPort, int serverPort) {
        this.publicPort = publicPort > 0 ? publicPort : serverPort;
        this.serverPort = serverPort;
    }

    /// 纯函数：组装 SRV 端口（publicport=0 时回落 server.port）。
    public static int srvPort(int publicPort, int serverPort) {
        return publicPort > 0 ? publicPort : serverPort;
    }

    /// 单网卡发布失败不致命：尝试下一个网络接口。
    void publishOnAllInterfaces() throws Exception {
        Enumeration<NetworkInterface> ifaces = NetworkInterface.getNetworkInterfaces();
        while (ifaces.hasMoreElements()) {
            NetworkInterface iface = ifaces.nextElement();
            try {
                if (!iface.isUp() || iface.isLoopback()) continue;
                InetAddress addr = iface.getInetAddresses().nextElement();
                JmDNS jmdns = JmDNS.create(addr);
                synchronized (holder) {
                    holder[0] = jmdns;
                }
                ServiceInfo info = ServiceInfo.create(
                        SERVICE_TYPE,
                        "hermitix-lobby",
                        srvPort(publicPort, serverPort),
                        0,
                        0,
                        "name=hermitix-lobby version=0.1.0");
                jmdns.registerService(info);
                System.out.println("[mdns] published " + SERVICE_TYPE + " port=" + srvPort(publicPort, serverPort) + " via " + iface.getName());
                return;
            } catch (Exception e) {
                System.err.println("[mdns] publish on " + iface.getName() + " failed: " + e);
            }
        }
        throw new IllegalStateException("no publishable network interface");
    }

    public void start() {
        worker = new Thread(this, "hermitix-lobby-mdns");
        worker.setDaemon(true);
        worker.start();
    }

    @Override
    public void run() {
        while (!Thread.currentThread().isInterrupted()) {
            try {
                publishOnAllInterfaces();
                synchronized (this) {
                    while (holder[0] != null && !Thread.currentThread().isInterrupted()) {
                        wait(30_000);
                    }
                }
            } catch (InterruptedException ie) {
                break;
            } catch (Exception e) {
                System.err.println("[mdns] publish failed, retrying in 30s: " + e);
                try { Thread.sleep(30_000); } catch (InterruptedException ie) { break; }
            }
        }
    }

    public void stop() {
        if (worker != null) worker.interrupt();
        synchronized (holder) {
            if (holder[0] != null) {
                try { holder[0].unregisterAllServices(); holder[0].close(); } catch (Exception ignored) {}
                holder[0] = null;
            }
        }
    }
}
