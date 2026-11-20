package com.bb_docs.hermitix.discovery;

import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** CP-6 公告内容：统一类型 + TXT 四键（name/version/api/capabilities）。 */
class DiscoveryAnnouncementTest {

    @Test
    void buildsTxtWithAllKeys() {
        DiscoveryAnnouncement a = new DiscoveryAnnouncement("hermitix-htpc", "0.1.0", 18080, "auth,lobby,media");
        assertEquals("_hermitix._tcp.local.", a.serviceInfoType(), "统一合并旧 lobby/media 两个类型");
        assertEquals(18080, a.port(), "对外端口优先");
        Map<String, String> txt = a.txt();
        assertEquals("hermitix-htpc", txt.get("name"));
        assertEquals("0.1.0", txt.get("version"));
        assertEquals("/api", txt.get("api"));
        assertEquals("auth,lobby,media", txt.get("capabilities"));
    }

    @Test
    void blankCapabilitiesFallsBackToCore() {
        DiscoveryAnnouncement a = new DiscoveryAnnouncement("n", "1", 80, " ");
        assertEquals("core", a.txt().get("capabilities"), "空能力回落 core");
    }
}
