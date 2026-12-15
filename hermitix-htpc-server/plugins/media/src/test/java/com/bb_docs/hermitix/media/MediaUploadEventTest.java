package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/**
 * COM-05 B0/B3 media 发布点核验：POST /api/media/upload（raw body 中转上传）成功后发布
 * MediaUploaded(objectKey, size, userId)——audit 死订阅复活 + notification 消费入口（设计 §2.3）。
 *
 * <p>口径注记：upload-url 预签名直传路径服务端不中转字节、无法观测完成时点，本批不发布
 * （直传完成确认属 createMedia 登记语义，非「上传成功」事件口径——登记为后续批增强项）。
 */
class MediaUploadEventTest {

    @Test
    @DisplayName("中转上传成功：201 + MediaUploaded(objectKey/size/userId) 发布")
    void uploadPublishesMediaUploaded() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            List<ServerEvent> busEvents = new ArrayList<>();
            EventBus fakeBus = new EventBus() {
                @Override
                public <E extends ServerEvent> void publish(E event) {
                    busEvents.add(event);
                }

                @Override
                public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, java.util.function.Consumer<E> listener) {
                    return () -> { };
                }
            };
            MediaEndpoints.Ctx ctx = new MediaEndpoints.Ctx(fx.data, MediaPluginConfig.empty(), fx.storage,
                    null, null, null, null, null, fx.auth, null, null, fakeBus);
            MediaTestRouter router = new MediaTestRouter();
            MediaEndpoints.register(router, ctx);

            // raw body 中转通道：端点只取字节内容/长度（不解析 JSON），文本通道 UTF-8 编码即字节
            String fileContent = "fake-video-content";
            byte[] fileBytes = fileContent.getBytes(java.nio.charset.StandardCharsets.UTF_8);
            MediaTestExchange ex = fx.exchange("POST", "/api/media/upload", null,
                    "object_key=media/videos/evt.mp4&title=evt", fileContent);
            ex.withPrincipal(new Principal("u1", "u1", Set.of(), Set.of(), "dev-test"));
            router.dispatch(ex);

            assertEquals(201, ex.captured().status(), "上传成功 201");
            ServerEvent.MediaUploaded uploaded = busEvents.stream()
                    .filter(x -> x instanceof ServerEvent.MediaUploaded)
                    .map(x -> (ServerEvent.MediaUploaded) x).findFirst().orElseThrow();
            assertEquals("media/videos/evt.mp4", uploaded.objectKey());
            assertEquals(fileBytes.length, uploaded.size());
            assertEquals("u1", uploaded.userId(), "路由目标=Principal.userId()");
            assertNotNull(uploaded.occurredAt());
        }
    }

    @Test
    @DisplayName("无事件总线（events=null 测试夹具默认）：上传照常 201 不发布（防御空指针）")
    void uploadWithoutBusStaysSilent() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            // fixture ctx events=null（B0 前形态）；fixture router 仅登记播放器特性路由，此处另装全量端点
            MediaTestRouter router = new MediaTestRouter();
            MediaEndpoints.register(router, fx.ctx);
            MediaTestExchange ex = fx.exchange("POST", "/api/media/upload", null,
                    "object_key=media/videos/silent.mp4", "x");
            ex.withPrincipal(MediaPlayerTestFixture.principal("u1"));
            router.dispatch(ex);
            assertEquals(201, ex.captured().status(), "无总线不影响上传主流程");
        }
    }
}
