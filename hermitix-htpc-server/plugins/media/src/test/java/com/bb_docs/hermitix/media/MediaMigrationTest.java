package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.CategoryMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.Category;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 迁移冒烟：V1~V14 必须在 H2（MODE=MySQL）上全部成功执行。
 *
 * <p>重点覆盖 V6（MySQL 方言 {@code ALTER TABLE ... DROP INDEX}）：若 H2 不兼容，
 * history 里就不会出现版本 6，测试直接失败，而不是悄悄跳过。
 *
 * <p>注意：H2 MySQL 模式下 Flyway 的 history 表/列是带引号的小写标识符，
 * 查询时必须原样加双引号，否则会被解析成大写名而找不到对象。
 */
class MediaMigrationTest {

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

    @Test
    void allMigrationsAppliedThroughTranscodeAudioTrackV14() throws Exception {
        List<String> versions = new ArrayList<>();
        String sql = "SELECT \"version\", \"success\" FROM \"" + MediaH2DataAccess.HISTORY_TABLE
                + "\" ORDER BY \"installed_rank\"";
        try (Connection connection = data.dataSource().getConnection();
             PreparedStatement statement = connection.prepareStatement(sql)) {
            try (ResultSet rs = statement.executeQuery()) {
                while (rs.next()) {
                    assertTrue(rs.getBoolean(2), "迁移必须执行成功: " + rs.getString(1));
                    String version = rs.getString(1);
                    if (version != null) {
                        // 基线行（baselineOnMigrate 产生）version 为 null，不计入迁移版本
                        versions.add(version);
                    }
                }
            }
        }
        // 第239轮：媒体库空间密码 V11；播放器功能点 V12（收藏/字幕/音轨/选择/跳片头片尾）——新迁移必须同步版本清单（守卫）。
        // V13=字幕用户偏好（并行批 media-subtitle-lyrics）；V14=路径A（声道切换·转码派生）transcode_task.audio_track_index。
        assertEquals(List.of("1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14"), versions,
                "V1~V14 must all run on H2 (probe-cache V7, library-tree V8, poster-key V9, library-storage V10, library-password V11, player-features V12, subtitle-pref V13, transcode-audio-track V14)");
    }

    @Test
    void v14AddsAudioTrackIndexColumnToTranscodeTask() throws Exception {
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null, "TRANSCODE_TASK", "AUDIO_TRACK_INDEX")) {
            assertTrue(rs.next(), "V14 必须为 transcode_task 增加 audio_track_index 列");
            String typeName = rs.getString("TYPE_NAME").toUpperCase(Locale.ROOT);
            assertTrue(typeName.equals("INT") || typeName.equals("INTEGER"),
                    "audio_track_index 应为整数列（INT/INTEGER，随方言）: " + typeName);
            assertEquals("YES", rs.getString("IS_NULLABLE"), "可空列（null=普通转码）");
        }
    }

    @Test
    void v13SubtitlePrefTableStructurePrimaryKeyUserItem() throws Exception {
        List<String> columns = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null,
                     "MEDIA_SUBTITLE_PREF", null)) {
            while (rs.next()) {
                columns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(columns.containsAll(List.of("USER_ID", "ITEM_ID", "SUBTITLE_ID", "UPDATED_AT")),
                "media_subtitle_pref 列缺失: " + columns);

        // 主键 (user_id, item_id)：用户×条目一行（与 V12 media_audio_pref 同构）
        Set<String> pkColumns = new HashSet<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getPrimaryKeys(connection.getCatalog(), null,
                     "MEDIA_SUBTITLE_PREF")) {
            while (rs.next()) {
                pkColumns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(pkColumns.containsAll(List.of("USER_ID", "ITEM_ID")),
                "media_subtitle_pref 主键须为 (user_id, item_id): " + pkColumns);
    }

    @Test
    void v6DroppedRedundantIndexesOnMediaItem() throws Exception {
        List<String> indexNames = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection()) {
            try (ResultSet rs = connection.getMetaData().getIndexInfo(
                    connection.getCatalog(), null, "MEDIA_ITEM", true, false)) {
                while (rs.next()) {
                    String table = rs.getString("TABLE_NAME");
                    if (table != null && table.equalsIgnoreCase("media_item")) {
                        indexNames.add(rs.getString("INDEX_NAME"));
                    }
                }
            }
        }
        assertFalse(indexNames.stream().anyMatch(n -> n.equalsIgnoreCase("idx_media_item_object_key")),
                "V6 应删除被唯一键覆盖的冗余索引 idx_media_item_object_key");
        assertTrue(indexNames.stream().anyMatch(n -> n.toUpperCase(Locale.ROOT).startsWith("UK_MEDIA_ITEM_OBJECT_KEY")),
                "唯一键 uk_media_item_object_key 必须保留");
    }

    @Test
    void defaultCategoriesAreSeeded() {
        List<?> categories = data.mapper(CategoryMapper.class).findAll();
        assertEquals(4, categories.size(), "V1 应播种 4 个默认分类");
        assertTrue(categories.stream().allMatch(c -> c != null));
    }

    @Test
    void categoryUpdateRenamesInPlace() {
        CategoryMapper mapper = data.mapper(CategoryMapper.class);
        Category created = new Category();
        created.setId("cat-rename-test");
        created.setName("旧名称");
        assertEquals(1, mapper.insert(created), "插入应影响 1 行");
        created.setName("新名称");
        assertEquals(1, mapper.update(created), "改名应影响 1 行");
        assertEquals("新名称", mapper.findById("cat-rename-test").getName(), "改名后应读到新名称");
    }

    @Test
    void findAllExposesItemCountPerCategory() {
        CategoryMapper cats = data.mapper(CategoryMapper.class);
        Category c1 = new Category();
        c1.setId("cat-count-a");
        c1.setName("计数分类");
        cats.insert(c1);
        com.bb_docs.hermitix.media.model.MediaItem i1 = new com.bb_docs.hermitix.media.model.MediaItem();
        i1.setId("item-count-1");
        i1.setUserId("local");
        i1.setObjectKey("media/count-1.mp4");
        i1.setCategoryId("cat-count-a");
        data.mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class).insert(i1);
        com.bb_docs.hermitix.media.model.MediaItem i2 = new com.bb_docs.hermitix.media.model.MediaItem();
        i2.setId("item-count-2");
        i2.setUserId("local");
        i2.setObjectKey("media/count-2.mp4");
        i2.setCategoryId("cat-count-a");
        data.mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class).insert(i2);
        Category reloaded = cats.findAll().stream()
                .filter(c -> "cat-count-a".equals(c.getId()))
                .findFirst().orElseThrow();
        assertEquals(Integer.valueOf(2), reloaded.getItemCount(), "findAll 应带每分类条目数");
    }

    @Test
    void listByCategoriesCoversSubtreeIds() {
        CategoryMapper cats = data.mapper(CategoryMapper.class);
        Category parent = new Category();
        parent.setId("cat-sub-par");
        parent.setName("父分类");
        cats.insert(parent);
        Category child = new Category();
        child.setId("cat-sub-kid");
        child.setName("子分类");
        child.setParentId("cat-sub-par");
        cats.insert(child);
        com.bb_docs.hermitix.media.mapper.MediaItemMapper items = data.mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class);
        com.bb_docs.hermitix.media.model.MediaItem a = new com.bb_docs.hermitix.media.model.MediaItem();
        a.setId("item-sub-1");
        a.setUserId("local");
        a.setObjectKey("media/sub-1.mp4");
        a.setCategoryId("cat-sub-par");
        items.insert(a);
        com.bb_docs.hermitix.media.model.MediaItem b = new com.bb_docs.hermitix.media.model.MediaItem();
        b.setId("item-sub-2");
        b.setUserId("local");
        b.setObjectKey("media/sub-2.mp4");
        b.setCategoryId("cat-sub-kid");
        items.insert(b);
        assertEquals(2, items.listByCategories(List.of("cat-sub-par", "cat-sub-kid"), 10, 0).size(),
                "按子树 id 查询应含子分类条目");
        assertEquals(2L, items.countByCategories(List.of("cat-sub-par", "cat-sub-kid")),
                "按子树 id 计数应含子分类条目");
    }

    @Test
    void subtreeCountsAggregateDescendants() {
        Category p = new Category();
        p.setId("agg-par");
        p.setName("父");
        p.setItemCount(1);
        Category c = new Category();
        c.setId("agg-kid");
        c.setName("子");
        c.setParentId("agg-par");
        c.setItemCount(2);
        Category g = new Category();
        g.setId("agg-grand");
        g.setName("孙");
        g.setParentId("agg-kid");
        g.setItemCount(3);
        Map<String, Integer> counts = com.bb_docs.hermitix.media.MediaEndpoints.subtreeCounts(List.of(p, c, g));
        assertEquals(Integer.valueOf(6), counts.get("agg-par"), "父计数应含子与孙");
        assertEquals(Integer.valueOf(5), counts.get("agg-kid"), "子计数应含孙");
        assertEquals(Integer.valueOf(3), counts.get("agg-grand"), "孙计数为直含数");
    }

    @Test
    void listRecentOrderIsDeterministicWithSameAndNullTimestamps() {
        com.bb_docs.hermitix.media.mapper.MediaItemMapper items = data.mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class);
        java.util.function.BiConsumer<String, String> insert = (id, cat) -> {
            com.bb_docs.hermitix.media.model.MediaItem m = new com.bb_docs.hermitix.media.model.MediaItem();
            m.setId(id);
            m.setUserId("local");
            m.setObjectKey("media/" + id + ".mp4");
            m.setCategoryId(cat);
            // createdAt 不设置（NULL）——旧数据与上传路径的历史形态
            items.insert(m);
        };
        insert.accept("ord-a", null);
        insert.accept("ord-b", null);
        List<com.bb_docs.hermitix.media.model.MediaItem> page1 = items.listRecent(1, 0);
        List<com.bb_docs.hermitix.media.model.MediaItem> page2 = items.listRecent(1, 1);
        assertEquals(1, page1.size());
        assertEquals(1, page2.size());
        assertNotEquals(page1.get(0).getId(), page2.get(0).getId(), "分页两页不得重复（需稳定次级排序键）");
        // 再取一次：顺序必须完全一致（确定性）
        List<com.bb_docs.hermitix.media.model.MediaItem> again = items.listRecent(2, 0);
        assertEquals(page1.get(0).getId(), again.get(0).getId(), "排序应确定（id DESC 次级键）");
        assertEquals(page2.get(0).getId(), again.get(1).getId(), "排序应确定（id DESC 次级键）");
    }

    @Test
    void canDeleteAllowsOwnerAndAdminOnly() {
        com.bb_docs.hermitix.server.api.security.Principal owner =
                new com.bb_docs.hermitix.server.api.security.Principal("u1", "u1", java.util.Set.of(), java.util.Set.of(), "d1");
        com.bb_docs.hermitix.server.api.security.Principal admin =
                new com.bb_docs.hermitix.server.api.security.Principal("u2", "admin", java.util.Set.of("admin"), java.util.Set.of(), "d2");
        com.bb_docs.hermitix.server.api.security.Principal stranger =
                new com.bb_docs.hermitix.server.api.security.Principal("u3", "u3", java.util.Set.of(), java.util.Set.of(), "d3");
        com.bb_docs.hermitix.media.model.MediaItem item = new com.bb_docs.hermitix.media.model.MediaItem();
        item.setId("i1");
        item.setUserId("u1");
        assertTrue(com.bb_docs.hermitix.media.MediaEndpoints.canDelete(owner, item), "归属者可删除");
        assertTrue(com.bb_docs.hermitix.media.MediaEndpoints.canDelete(admin, item), "admin 可删除");
        assertFalse(com.bb_docs.hermitix.media.MediaEndpoints.canDelete(stranger, item), "其他成员不可删除他人条目");
    }
}
