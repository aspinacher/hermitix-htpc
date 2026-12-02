package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 抓取作业表有界化回归（P1-5 内存治理）。
 *
 * <p>背景：jobs 原为只增不减（startBatch put、无 remove/clear），反复刮批会长会话
 * 进程内无界增长。修复：MAX_JOBS 容量上限 + cancelled 优先 / 最旧兜底的 FIFO 淘汰，
 * 已淘汰 id 以 ApiException(BAD_REQUEST) 显式失败（不再裸 NoSuchElement→500）。
 */
class LobbyScrapeServiceTest {

    /** 仅触碰 jobs 内存表，data/settings/密钥均不涉及的构造（刮批最小面）。 */
    private LobbyScrapeService service() {
        return new LobbyScrapeService(null, null, Optional.empty());
    }

    private static String batchIdOf(Map<String, Object> started) {
        Object id = started.get("batchId");
        assertNotNull(id, "startBatch 应返回 batchId");
        return String.valueOf(id);
    }

    @Test
    void jobsCappedAtMax() {
        LobbyScrapeService svc = service();
        for (int i = 0; i < LobbyScrapeService.MAX_JOBS + 8; i++) {
            svc.startBatch(List.of("q" + i));
        }
        assertEquals(LobbyScrapeService.MAX_JOBS, svc.jobCount(),
                "作业表应封顶在 MAX_JOBS（P1-5 有界）");
    }

    @Test
    void cancelledEvictedBeforeRunning() {
        LobbyScrapeService svc = service();
        List<String> ids = new ArrayList<>();
        for (int i = 0; i < LobbyScrapeService.MAX_JOBS; i++) {
            ids.add(batchIdOf(svc.startBatch(List.of("q" + i))));
        }
        // 取消最旧的一个（终态），再触发一次溢出。
        svc.cancelBatch(ids.get(0));
        String extra = batchIdOf(svc.startBatch(List.of("overflow")));
        assertEquals(LobbyScrapeService.MAX_JOBS, svc.jobCount(), "溢出后仍应封顶");
        ApiException gone = assertThrows(ApiException.class, () -> svc.batchStatus(ids.get(0)),
                "已取消的最旧作业应被优先淘汰");
        assertEquals(ErrorCode.BAD_REQUEST, gone.code(), "已淘汰 id 应映射 BAD_REQUEST");
        assertDoesNotThrow(() -> svc.batchStatus(ids.get(1)),
                "未被取消的次旧作业不应被误淘汰");
        assertDoesNotThrow(() -> svc.batchStatus(extra), "新作业应可查询");
    }

    @Test
    void statusOfUnknownJobMapsBadRequest() {
        LobbyScrapeService svc = service();
        ApiException failure = assertThrows(ApiException.class,
                () -> svc.batchStatus("never-started"));
        assertEquals(ErrorCode.BAD_REQUEST, failure.code(),
                "未知/已淘汰 id 应显式 BAD_REQUEST，不再落 500 内部错误");
        ApiException cancel = assertThrows(ApiException.class,
                () -> svc.cancelBatch("never-started"));
        assertEquals(ErrorCode.BAD_REQUEST, cancel.code(), "取消未知 id 同样显式失败");
    }

    @Test
    void oldestRunningEvictedWhenNoTerminal() {
        LobbyScrapeService svc = service();
        List<String> ids = new ArrayList<>();
        for (int i = 0; i < LobbyScrapeService.MAX_JOBS; i++) {
            ids.add(batchIdOf(svc.startBatch(List.of("q" + i))));
        }
        svc.startBatch(List.of("overflow"));
        assertEquals(LobbyScrapeService.MAX_JOBS, svc.jobCount(), "无终态时按最旧兜底淘汰");
        assertThrows(ApiException.class, () -> svc.batchStatus(ids.get(0)),
                "无终态时最旧整体作业应被淘汰");
        assertDoesNotThrow(() -> svc.batchStatus(ids.get(1)), "次旧作业应留存");
    }
}