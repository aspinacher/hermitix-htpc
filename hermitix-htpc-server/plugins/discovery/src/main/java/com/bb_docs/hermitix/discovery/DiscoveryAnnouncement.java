package com.bb_docs.hermitix.discovery;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * mDNS 公告内容（CP-6）：统一服务类型 _hermitix._tcp.local.（合并旧 lobby/media 两个类型），
 * TXT 携带 name/version/api/capabilities；对外端口优先（SRV 用 advertised-port）。
 */
public final class DiscoveryAnnouncement {

    /** 统一服务类型（含 local. 域）。 */
    public static final String SERVICE_TYPE = "_hermitix._tcp.local.";

    private final String instanceName;
    private final String version;
    private final int advertisedPort;
    private final String capabilities;

    public DiscoveryAnnouncement(String instanceName, String version, int advertisedPort, String capabilities) {
        this.instanceName = instanceName;
        this.version = version;
        this.advertisedPort = advertisedPort;
        this.capabilities = capabilities;
    }

    /** 服务实例全名（JmDNS registerService 用）。 */
    public String serviceInfoType() {
        return SERVICE_TYPE;
    }

    public String instanceName() {
        return instanceName;
    }

    public int port() {
        return advertisedPort;
    }

    /** TXT 记录（值全为字符串，jmdns 要求）。 */
    public Map<String, String> txt() {
        Map<String, String> txt = new LinkedHashMap<>();
        txt.put("name", instanceName);
        txt.put("version", version);
        txt.put("api", "/api");
        txt.put("capabilities", capabilities == null || capabilities.isBlank() ? "core" : capabilities);
        return txt;
    }
}
