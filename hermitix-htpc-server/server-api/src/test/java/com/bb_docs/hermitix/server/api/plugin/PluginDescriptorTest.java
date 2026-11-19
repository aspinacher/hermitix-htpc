package com.bb_docs.hermitix.server.api.plugin;

import org.junit.jupiter.api.Test;

import java.util.Properties;

import static org.junit.jupiter.api.Assertions.*;

class PluginDescriptorTest {

    @Test
    void parsesManifestStyleProperties() {
        Properties p = new Properties();
        p.setProperty("Plugin-Id", "lobby-plugin");
        p.setProperty("Plugin-Class", "com.bb_docs.hermitix.lobby.LobbyPlugin");
        p.setProperty("Plugin-Version", "1.2.0");
        p.setProperty("Plugin-Dependencies", "auth-plugin@>=1.0.0,data-plugin@1.0.0");
        p.setProperty("Plugin-Platform-Version", "1.4.0");

        PluginDescriptor d = PluginDescriptor.from(p);
        assertEquals("lobby-plugin", d.id());
        assertEquals(2, d.dependencies().size());
        assertEquals("auth-plugin", d.dependencies().get(0).pluginId());
        assertEquals("1.0.0", d.dependencies().get(0).minVersion());
        assertEquals("bb_docs", d.provider());
    }

    @Test
    void platformVersionCompatibilityByMajor() {
        Properties p = new Properties();
        p.setProperty("Plugin-Id", "x");
        p.setProperty("Plugin-Class", "X");
        p.setProperty("Plugin-Version", "1.0.0");
        p.setProperty("Plugin-Platform-Version", "1.0.0");
        PluginDescriptor d = PluginDescriptor.from(p);
        assertTrue(d.compatibleWith("1.7.0"));
        assertTrue(d.compatibleWith("1.0.0"));
        assertFalse(d.compatibleWith("0.9.0"));
    }

    @Test
    void noDependenciesIsEmptyList() {
        Properties p = new Properties();
        p.setProperty("Plugin-Id", "x");
        p.setProperty("Plugin-Class", "X");
        p.setProperty("Plugin-Version", "1.0.0");
        assertTrue(PluginDescriptor.from(p).dependencies().isEmpty());
    }
}
