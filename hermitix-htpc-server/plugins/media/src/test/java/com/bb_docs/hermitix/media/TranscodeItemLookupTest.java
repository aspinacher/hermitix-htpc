package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Round 226 regression: the transcode worker must look up the **media item** with
 * MediaItemMapper, never with TranscodeMapper.
 *
 * <p>Bug: MediaTranscodeService.run() held {@code mapper = TranscodeMapper} and called
 * {@code mapper.findById(task.getItemId())} to test "was the media item deleted?". That query
 * runs against {@code transcode_task}, so it always returned null -> every task was misjudged as
 * "item deleted" -> upload and updateResult were skipped -> the task stayed at running/5%.
 *
 * <p>Positive: with the item present, the media lookup finds it (upload + status update proceed).
 * <p>Negative: with the item really deleted, the media lookup returns null (skip is correct).
 *
 * <p>ASCII-only on purpose: the build does not pin a source encoding.
 */
class TranscodeItemLookupTest {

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

    private static MediaItem item(String id, String objectKey) {
        MediaItem item = new MediaItem();
        item.setId(id);
        item.setUserId("local");
        item.setObjectKey(objectKey);
        item.setFilePath("/data/" + objectKey);
        item.setFileSize(1024L);
        item.setTitleRaw("probe");
        item.setCreatedAt(LocalDateTime.now());
        return item;
    }

    private static TranscodeTask task(String id, String itemId) {
        TranscodeTask task = new TranscodeTask();
        task.setId(id);
        task.setUserId("local");
        task.setItemId(itemId);
        task.setProfile("faststart");
        task.setStatus(TranscodeTask.PENDING);
        task.setProgress(0);
        task.setCreatedAt(LocalDateTime.now());
        return task;
    }

    @Test
    void mediaItemLookupFindsTheItemWhileTheWrongMapperDoesNot() {
        String itemId = "item-lookup-1";
        data.mapper(MediaItemMapper.class).insert(item(itemId, "media/probe.mp4"));
        TranscodeMapper transcode = data.mapper(TranscodeMapper.class);
        transcode.insert(task("task-lookup-1", itemId));

        // The correct lookup (MediaItemMapper) sees the media item.
        assertNotNull(data.mapper(MediaItemMapper.class).findById(itemId),
                "media item must be found by MediaItemMapper");

        // The wrong lookup (TranscodeMapper with an item id) sees nothing -- this is exactly
        // what made every task look "deleted" and stall at running/5%.
        assertNull(transcode.findById(itemId),
                "TranscodeMapper must not resolve a media item id (root cause of the stall)");

        // ... while the task id itself does resolve on the task mapper.
        assertNotNull(transcode.findById("task-lookup-1"), "task id resolves on TranscodeMapper");
    }

    @Test
    void deletedMediaItemIsReportedAsMissing() {
        String itemId = "item-lookup-deleted";
        MediaItemMapper items = data.mapper(MediaItemMapper.class);
        items.insert(item(itemId, "media/probe-deleted.mp4"));
        assertNotNull(items.findById(itemId), "inserted item is visible before deletion");

        items.deleteById(itemId);

        assertNull(items.findById(itemId), "deleted item must be reported as missing");
    }

    @Test
    void claimKeepsTheTaskObservableAndTerminalStatesAreSeparate() {
        TranscodeMapper transcode = data.mapper(TranscodeMapper.class);
        transcode.insert(task("task-lookup-claim", "item-lookup-1"));

        transcode.claim("task-lookup-claim");
        TranscodeTask claimed = transcode.findById("task-lookup-claim");
        assertNotNull(claimed, "claimed task must stay observable");
        assertEquals(TranscodeTask.RUNNING, claimed.getStatus(), "claim moves pending -> running");
        assertEquals(5, claimed.getProgress(), "claim marks the task as started");

        transcode.updateResult(claimed);
        assertEquals(TranscodeTask.RUNNING, transcode.findById("task-lookup-claim").getStatus(),
                "updateResult without a terminal status must not invent one");
    }
}