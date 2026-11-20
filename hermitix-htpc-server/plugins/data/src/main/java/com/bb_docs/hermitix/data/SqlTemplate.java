package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;

import java.util.Objects;
import java.util.function.Supplier;

/**
 * 事务助手（FP-C32，01 §7：openSession(false) + 手动 commit/rollback，虚拟线程安全）。
 * 会话经 ScopedValue（JEP 506，JDK25 定稿）在当前调用作用域内绑定，body 内用 {@link #session()} 取会话。
 */
public final class SqlTemplate {

    private static final ScopedValue<SqlSession> CURRENT_SESSION = ScopedValue.newInstance();

    private final SqlSessionFactory factory;

    public SqlTemplate(SqlSessionFactory factory) {
        this.factory = Objects.requireNonNull(factory, "factory");
    }

    public SqlSessionFactory factory() {
        return factory;
    }

    /** 事务内执行：正常返回即提交，运行时异常/Error 回滚后原样抛出。 */
    public void inTx(Runnable body) {
        inTxReturning(() -> {
            body.run();
            return null;
        });
    }

    public <T> T inTxReturning(Supplier<T> body) {
        Objects.requireNonNull(body, "body");
        try (SqlSession session = factory.openSession(false)) {
            try {
                T result = ScopedValue.where(CURRENT_SESSION, session).call(body::get);
                session.commit();
                return result;
            } catch (RuntimeException | Error failure) {
                session.rollback();
                throw failure;
            }
        }
    }

    /** 只读执行：autoCommit 会话，同样经 ScopedValue 绑定。 */
    public <T> T query(Supplier<T> body) {
        Objects.requireNonNull(body, "body");
        try (SqlSession session = factory.openSession(true)) {
            return ScopedValue.where(CURRENT_SESSION, session).call(body::get);
        }
    }

    /** 当前作用域内的事务/只读会话；不在 query/inTx 内调用即抛（防误用裸会话）。 */
    public SqlSession session() {
        if (CURRENT_SESSION.isBound()) {
            return CURRENT_SESSION.get();
        }
        throw new IllegalStateException("data-plugin: 当前作用域无 SqlSession（须在 SqlTemplate.query/inTx 内使用）");
    }
}
