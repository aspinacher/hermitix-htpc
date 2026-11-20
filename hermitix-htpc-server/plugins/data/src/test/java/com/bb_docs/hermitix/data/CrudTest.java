package com.bb_docs.hermitix.data;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** H2 上 insert/select/update 往返（含下划线转驼峰映射）。 */
class CrudTest {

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
    @DisplayName("H2 CRUD：insert 后 selectById 原样读回，created_at 映射为 createdAt")
    void insertSelectRoundTrip() {
        Long id = data.sql().query(() -> {
            NoteMapper mapper = data.sql().session().getMapper(NoteMapper.class);
            Note note = new Note();
            note.setTitle("title-a");
            note.setBody("body-a");
            assertEquals(1, mapper.insert(note));
            return note.getId();
        });
        assertNotNull(id);

        Note found = data.sql().query(
                () -> data.sql().session().getMapper(NoteMapper.class).selectById(id));
        assertEquals("title-a", found.getTitle());
        assertEquals("body-a", found.getBody());
        assertNotNull(found.getCreatedAt(), "created_at 应经 mapUnderscoreToCamelCase 映射到 createdAt");
    }

    @Test
    @DisplayName("H2 CRUD：update 生效、countAll 随行数变化、查无返 null")
    void updateAndCount() {
        int before = data.sql().query(() -> data.sql().session().getMapper(NoteMapper.class).countAll());
        Long id = data.sql().query(() -> {
            NoteMapper mapper = data.sql().session().getMapper(NoteMapper.class);
            Note note = new Note();
            note.setTitle("to-update");
            note.setBody("b");
            mapper.insert(note);
            return note.getId();
        });
        int afterInsert = data.sql().query(() -> data.sql().session().getMapper(NoteMapper.class).countAll());
        assertEquals(before + 1, afterInsert);

        int updated = data.sql().query(
                () -> data.sql().session().getMapper(NoteMapper.class).updateTitle(id, "updated"));
        assertEquals(1, updated);

        Note reloaded = data.sql().query(
                () -> data.sql().session().getMapper(NoteMapper.class).selectById(id));
        assertEquals("updated", reloaded.getTitle());

        long missingId = id + 10_000L;
        Note missing = data.sql().query(
                () -> data.sql().session().getMapper(NoteMapper.class).selectById(missingId));
        assertNull(missing, "查无此行应返回 null");
    }
}
