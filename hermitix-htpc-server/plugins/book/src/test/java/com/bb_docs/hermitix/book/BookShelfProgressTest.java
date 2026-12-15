package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.ProgressMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.ReadingProgress;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** BK-2/BK-4：书架检索语义 + 进度保存恢复（H2 真实迁移，不连 S3）。 */
class BookShelfProgressTest {

    private BookH2DataAccess data;
    private String pdfId;
    private String epubId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        // 2026-12-16：时间戳显式拉开间隔——原先依赖两次连续 now() 的时差定序，
        // 同刻时 ORDER BY created_at DESC 出现歧义（实证 H2 小表平票时稳定先插在前，
        // 3/3 失败「期望沙丘却得三体」）。排序语义本身正确（SQL 为 DESC），是测试数据歧义。
        pdfId = insert("三体", "刘慈欣", "pdf", 1024L, LocalDateTime.now().minusMinutes(5));
        epubId = insert("沙丘", "弗兰克·赫伯特", "epub", 2048L, LocalDateTime.now());
    }

    private String insert(String title, String author, String format, long size, LocalDateTime createdAt) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId("u1");
        b.setTitle(title);
        b.setAuthor(author);
        b.setFormat(format);
        b.setObjectKey("books/u1/" + UUID.randomUUID() + "." + format);
        b.setFileSize(size);
        b.setCreatedAt(createdAt);
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }

    @Test
    @DisplayName("书架：全量列表倒序；检索命中标题与作者；未命中为空")
    void shelfAndSearch() {
        BookMapper mapper = data.mapper(BookMapper.class);
        List<Book> all = mapper.search(null, 50, 0);
        assertEquals(2, all.size());
        assertEquals("沙丘", all.get(0).getTitle(), "created_at 倒序：后插的在前");

        assertEquals(1, mapper.search("三体", 50, 0).size());
        assertEquals(1, mapper.search("赫伯特", 50, 0).size(), "作者检索命中");
        assertEquals(0, mapper.search("不存在的书", 50, 0).size());
    }

    @Test
    @DisplayName("进度：首存 insert / 再存 update / 恢复一致")
    void progressUpsertAndRestore() {
        ProgressMapper progress = data.mapper(ProgressMapper.class);
        assertNull(progress.find("u1", pdfId), "未读时无进度");

        ReadingProgress p = new ReadingProgress();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("u1");
        p.setBookId(pdfId);
        p.setPosition("page-3");
        p.setPercent(30);
        p.setUpdatedAt(LocalDateTime.now());
        progress.insert(p);

        progress.update("u1", pdfId, "page-7", 70);
        ReadingProgress saved = progress.find("u1", pdfId);
        assertEquals("page-7", saved.getPosition());
        assertEquals(70, saved.getPercent());
        assertNotNull(saved.getUpdatedAt());

        ReadingProgress other = progress.find("u2", pdfId);
        assertNull(other, "进度按用户隔离");
    }

    @Test
    @DisplayName("详情：findById 命中与缺失")
    void findByIdSemantics() {
        assertNotNull(data.mapper(BookMapper.class).findById(pdfId));
        assertNull(data.mapper(BookMapper.class).findById("no-such-id"));
    }
}
