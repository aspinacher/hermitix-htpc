package com.bb_docs.hermitix.server.host.http;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.net.http.WebSocket;
import java.util.concurrent.CompletionStage;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;

/** P1-05 前置：宿主 WS 支撑真跑（握手 + 文本帧 + 会话回调）。 */
class WsSmokeTest {

    private NettyHttpServer server;

    @BeforeEach
    void setUp() throws Exception {
        RouterImpl router = new RouterImpl();
        router.ws("/ws/sync", new com.bb_docs.hermitix.server.api.http.WsHandler() {
            @Override
            public void onOpen(com.bb_docs.hermitix.server.api.http.WsSession session) {
                session.send("welcome");
            }

            @Override
            public void onMessage(com.bb_docs.hermitix.server.api.http.WsSession session, String text) {
                session.send("echo:" + text);
            }

            @Override
            public void onClose(com.bb_docs.hermitix.server.api.http.WsSession session) {
            }
        });
        router.get("/smoke", ex -> ex.response().json(200, "ok"));
        server = new NettyHttpServer(0, router);
        port = server.start();
    }

    private int port;

    @AfterEach
    void tearDown() {
        server.stop();
    }

    @Test
    void webSocketHandshakeAndTextFrames() throws Exception {
        CountDownLatch welcome = new CountDownLatch(1);
        CountDownLatch echo = new CountDownLatch(1);
        StringBuilder welcomeText = new StringBuilder();
        StringBuilder echoText = new StringBuilder();

        WebSocket socket = HttpClient.newHttpClient()
                .newWebSocketBuilder()
                .buildAsync(URI.create("ws://127.0.0.1:" + port + "/ws/sync"), new WebSocket.Listener() {
                    @Override
                    public CompletionStage<?> onText(WebSocket webSocket, CharSequence data, boolean last) {
                        if (welcome.getCount() > 0) {
                            welcomeText.append(data);
                            welcome.countDown();
                        } else {
                            echoText.append(data);
                            echo.countDown();
                        }
                        return WebSocket.Listener.super.onText(webSocket, data, last);
                    }
                }).join();

        socket.sendText("hello", true);
        assertTrue(welcome.await(5, TimeUnit.SECONDS), "应收到 onOpen 推送的 welcome");
        assertTrue(echo.await(5, TimeUnit.SECONDS), "应收到 echo 回复");
        assertEquals("welcome", welcomeText.toString());
        assertEquals("echo:hello", echoText.toString());
        socket.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    @Test
    void httpStillWorksWhenWsRoutesPresent() throws Exception {
        HttpResponse<String> resp = HttpClient.newHttpClient().send(
                java.net.http.HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + port + "/smoke")).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals(200, resp.statusCode());
        assertTrue(resp.body().contains("ok"));
    }
}
