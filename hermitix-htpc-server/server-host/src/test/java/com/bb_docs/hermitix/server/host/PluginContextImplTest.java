package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.host.http.RouterImpl;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertSame;

/** Regression tests for service resolution through PluginContextImpl. */
class PluginContextImplTest {

    @Test
    void authResolvesServiceRegisteredAfterContextCreation(@TempDir(factory = WorkspaceTempDir.class) Path tmp) {
        ServiceRegistry registry = new ServiceRegistry();
        LoadedPlugin plugin = new LoadedPlugin(
                new PluginDescriptor("test-plugin", "test.Plugin", "1.0.0", "bb_docs", List.of(), "1.0.0"),
                tmp,
                null);
        PluginContextImpl context = new PluginContextImpl(
                plugin,
                registry,
                new RouterImpl(),
                new InMemoryEventBus(),
                null);
        AuthService expected = new AuthService() {
            @Override
            public Principal authenticate(String token) {
                return null;
            }

            @Override
            public void requirePermission(String permission) {
                // no-op
            }

            @Override
            public Principal current() {
                return null;
            }

            @Override
            public void setUserRole(String userId, String role) {
                // no-op（测试替身）
            }

            @Override
            public void setUserDisabled(String userId, boolean disabled) {
                // no-op（测试替身）
            }

            @Override
            public void resetUserPassword(String userId, String newPassword) {
                // no-op（测试替身）
            }
        };

        registry.register(AuthService.class, expected);

        assertSame(expected, context.auth(),
                "auth() must resolve the AuthService registered after the context was created");
    }
}
