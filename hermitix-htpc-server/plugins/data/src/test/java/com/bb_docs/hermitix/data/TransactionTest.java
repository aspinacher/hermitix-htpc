package com.bb_docs.hermitix.data;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/** SqlTemplate 事务：提交 / 回滚 / 会话作用域。 */
class TransactionTest {

    private DataAccess data;

    @BeforeEach
    void setUp() {
        data = H2Support.migrated(H2Support.uniqueTag());
    }

    @AfterEach
    void tearDown() {
        data.close();
    }

    @Test
    @DisplayName("事务提交：inTxReturning 内 insert，commit 后新会话可见")
    void commitPersists() {
        Long id = data.sql().inTxReturning(() -> {
            NoteMapper mapper = data.sql().session().getMapper(NoteMapper.class);
            Note note = new Note();
            note.setTitle("tx-commit");
            note.setBody("b");
            assertEquals(1, mapper.insert(note));
            return note.getId();
        });
        assertNotNull(id);
        Note found = data.sql().query(
                () -> data.sql().session().getMapper(NoteMapper.class).selectById(id));
        assertNotNull(found);
        assertEquals("tx-commit", found.getTitle());
    }

    @Test
    @DisplayName("事务回滚：inTx 内 insert 后抛异常，rollback 后行数不变")
    void rollbackDiscards() {
        int before = data.sql().query(() -> data.sql().session().getMapper(NoteMapper.class).countAll());
        assertThrows(IllegalStateException.class, () -> data.sql().inTx(() -> {
            NoteMapper mapper = data.sql().session().getMapper(NoteMapper.class);
            Note note = new Note();
            note.setTitle("tx-rollback");
            note.setBody("b");
            mapper.insert(note);
            throw new IllegalStateException("boom");
        }));
        int after = data.sql().query(() -> data.sql().session().getMapper(NoteMapper.class).countAll());
        assertEquals(before, after);
    }

    @Test
    @DisplayName("会话作用域：脱离 query/inTx 后 sql().session() 立即失败")
    void sessionIsScopedToTemplate() {
        assertThrows(IllegalStateException.class, () -> data.sql().session());
    }
}
