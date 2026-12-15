package com.bb_docs.hermitix.server.host.http;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.net.http.WebSocket;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.CompletionStage;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 宿主 WS 支撑真跑（P1-05 前置 + 轮 263/264 WS 管线修复）。
 * 覆盖：单路由无 query 握手、多 WS 路由并存、?query 握手、token 透传、按路径分派、HTTP 与 WS 共存。
 */
class WsSmokeTest {

    private NettyHttpServer server;
    private int port;

    @BeforeEach
    void setUp() throws Exception {
        RouterImpl router = new RouterImpl();
        // /ws/sync：保持原冒烟语义（welcome / echo:）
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
        // /ws/room：第二条 WS 路由，验证多路由并存 + query 握手 + token 透传 + 按路径分派
        router.ws("/ws/room", new com.bb_docs.hermitix.server.api.http.WsHandler() {
            @Override
            public void onOpen(com.bb_docs.hermitix.server.api.http.WsSession session) {
                session.send("room-open:" + session.authToken());
            }

            @Override
            public void onMessage(com.bb_docs.hermitix.server.api.http.WsSession session, String text) {
                session.send("room-echo:" + text);
            }

            @Override
            public void onClose(com.bb_docs.hermitix.server.api.http.WsSession session) {
            }
        });
        router.get("/smoke", ex -> ex.response().json(200, "ok"));
        server = new NettyHttpServer(0, router);
        port = server.start();
    }

    @AfterEach
    void tearDown() {
        server.stop();
    }

    /** 原用例：单路由无 query 握手 + 文本帧往返。 */
    @Test
    void webSocketHandshakeAndTextFrames() throws Exception {
        List<String> msgs = collect();
        CountDownLatch latch = new CountDownLatch(2);
        WebSocket socket = connect("/ws/sync", msgs, latch);
        socket.sendText("hello", true);
        assertTrue(latch.await(5, TimeUnit.SECONDS), "应收到 welcome 与 echo");
        assertEquals("welcome", msgs.get(0));
        assertEquals("echo:hello", msgs.get(1));
        socket.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    /** 新增：多 WS 路由并存——第二条路由 /ws/room 无 query 也能握手（旧实现 405）。 */
    @Test
    void secondRouteHandshakeWithoutQuery() throws Exception {
        List<String> msgs = collect();
        CountDownLatch latch = new CountDownLatch(1);
        WebSocket socket = connect("/ws/room", msgs, latch);
        assertTrue(latch.await(5, TimeUnit.SECONDS), "/ws/room 应完成握手并推送 room-open");
        assertEquals("room-open:null", msgs.get(0));
        socket.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    /** 新增：?query 握手 /ws/room?token=x → 101，且 token 经 WsSession.authToken 透传。 */
    @Test
    void roomHandshakeWithQueryString() throws Exception {
        List<String> msgs = collect();
        CountDownLatch latch = new CountDownLatch(1);
        WebSocket socket = connect("/ws/room?token=jwt123", msgs, latch);
        assertTrue(latch.await(5, TimeUnit.SECONDS), "/ws/room?token=x 应完成握手");
        assertEquals("room-open:jwt123", msgs.get(0));
        socket.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    /** 新增：?query 握手 /ws/sync?token=x → 101（旧实现 405）。 */
    @Test
    void syncHandshakeWithQueryString() throws Exception {
        List<String> msgs = collect();
        CountDownLatch latch = new CountDownLatch(1);
        WebSocket socket = connect("/ws/sync?token=abc", msgs, latch);
        assertTrue(latch.await(5, TimeUnit.SECONDS), "/ws/sync?token=x 应完成握手");
        assertEquals("welcome", msgs.get(0));
        socket.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    /** 新增：按路径分派消息——两路由各回各的 handler，互不串扰。 */
    @Test
    void messagesDispatchByPath() throws Exception {
        List<String> syncMsgs = collect();
        CountDownLatch syncLatch = new CountDownLatch(2);
        WebSocket sync = connect("/ws/sync", syncMsgs, syncLatch);
        sync.sendText("ping", true);
        assertTrue(syncLatch.await(5, TimeUnit.SECONDS), "/ws/sync 应收到 welcome 与 echo");
        assertEquals("welcome", syncMsgs.get(0));
        assertEquals("echo:ping", syncMsgs.get(1));

        List<String> roomMsgs = collect();
        CountDownLatch roomLatch = new CountDownLatch(2);
        WebSocket room = connect("/ws/room", roomMsgs, roomLatch);
        room.sendText("ping", true);
        assertTrue(roomLatch.await(5, TimeUnit.SECONDS), "/ws/room 应收到 room-open 与 room-echo");
        assertEquals("room-open:null", roomMsgs.get(0));
        assertEquals("room-echo:ping", roomMsgs.get(1));

        sync.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
        room.sendClose(WebSocket.NORMAL_CLOSURE, "bye");
    }

    /** 原用例：普通 HTTP 在多 WS 路由存在时仍可用（/ws 前缀不得劫持普通 HTTP）。 */
    @Test
    void httpStillWorksWhenWsRoutesPresent() throws Exception {
        HttpResponse<String> resp = HttpClient.newHttpClient().send(
                HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + port + "/smoke")).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals(200, resp.statusCode());
        assertTrue(resp.body().contains("ok"));
    }

    // ---------------------------------------------------------------- helpers

    private WebSocket connect(String pathWithQuery, List<String> sink, CountDownLatch latch) {
        return HttpClient.newHttpClient()
                .newWebSocketBuilder()
                .buildAsync(URI.create("ws://127.0.0.1:" + port + pathWithQuery), collector(sink, latch))
                .join();
    }

    private static List<String> collect() {
        return Collections.synchronizedList(new ArrayList<>());
    }

    private static WebSocket.Listener collector(List<String> sink, CountDownLatch latch) {
        return new WebSocket.Listener() {
            @Override
            public CompletionStage<?> onText(WebSocket webSocket, CharSequence data, boolean last) {
                sink.add(data.toString());
                latch.countDown();
                return WebSocket.Listener.super.onText(webSocket, data, last);
            }
        };
    }
}
