package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * Transcode task cancellation state machine (Q-P24), against the real mapper XML on H2.
 *
 * <p>Positive: pending / running -> cancelled (one affected row).
 * <p>Negative: done / failed / cancelled are terminal states and must stay untouched
 * (zero affected rows -> the endpoint answers idempotently with the current status).
 *
 * <p>ASCII-only on purpose: the build does not pin a source encoding, so non-ASCII
 * literals would depend on the platform default charset.
 */
class TranscodeCancelTest {

    private MediaH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MediaH2DataAccess.start();
        data.registerMappers(MediaMappers.all());
        data.assertMappersRegistered(MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private static TranscodeTask task(String id, String status) {
        TranscodeTask task = new TranscodeTask();
        task.setId(id);
        task.setUserId("local");
        task.setItemId("item-1");
        task.setProfile("universal-mp4");
        task.setStatus(status);
        task.setProgress(0);
        task.setCreatedAt(LocalDateTime.now());
        return task;
    }

    @Test
    void pendingAndRunningTasksAreCancelled() {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        mapper.insert(task("t-pending", TranscodeTask.PENDING));
        mapper.insert(task("t-running", TranscodeTask.RUNNING));

        assertEquals(1, mapper.cancelById("t-pending"), "pending task must be cancellable");
        assertEquals(1, mapper.cancelById("t-running"), "running task must be cancellable");

        TranscodeTask pending = mapper.findById("t-pending");
        assertNotNull(pending, "row is kept after cancellation (history preserved)");
        assertEquals(TranscodeTask.CANCELLED, pending.getStatus(), "pending must become cancelled");
        assertEquals(TranscodeTask.CANCELLED, mapper.findById("t-running").getStatus());
    }

    @Test
    void terminalTasksAreNotAffectedAndCancelIsIdempotent() {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        mapper.insert(task("t-done", TranscodeTask.DONE));
        mapper.insert(task("t-failed", TranscodeTask.FAILED));
        mapper.insert(task("t-cancelled", TranscodeTask.CANCELLED));

        assertEquals(0, mapper.cancelById("t-done"), "done is terminal and must not be overwritten");
        assertEquals(0, mapper.cancelById("t-failed"), "failed is terminal and must not be overwritten");
        assertEquals(0, mapper.cancelById("t-cancelled"), "repeated cancel must be idempotent");

        assertEquals(TranscodeTask.DONE, mapper.findById("t-done").getStatus());
        assertEquals(TranscodeTask.FAILED, mapper.findById("t-failed").getStatus());
 assertEquals(TranscodeTask.CANCELLED, mapper.findById("t-cancelled").getStatus());
    }

    @Test
    void cancellingUnknownTaskAffectsNoRow() {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        assertEquals(0, mapper.cancelById("t-missing"), "unknown task must affect no row (endpoint answers 404)");
    }
}
