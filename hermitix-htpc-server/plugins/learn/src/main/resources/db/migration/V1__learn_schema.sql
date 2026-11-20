-- learn-plugin schema（M4，docs/05 主功能扩展方案）
-- SM-2 简化：ease 百分数（初始 250，下限 130），interval_days 间隔天数，due_at 到期时间
-- 复习评级：0=忘记 1=困难 2=正确 3=简单

CREATE TABLE learn_deck (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);

CREATE TABLE learn_card (
    id            VARCHAR(36)  NOT NULL,
    deck_id       VARCHAR(36)  NOT NULL,
    user_id       VARCHAR(64)  NOT NULL,
    front         VARCHAR(1000) NOT NULL,
    back          VARCHAR(2000) NOT NULL,
    ease          INT          NOT NULL DEFAULT 250,
    interval_days INT          NOT NULL DEFAULT 0,
    due_at        TIMESTAMP    NOT NULL,
    created_at    TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_card_deck ON learn_card (deck_id);
CREATE INDEX idx_learn_card_due ON learn_card (due_at);

CREATE TABLE learn_review_log (
    id          VARCHAR(36) NOT NULL,
    card_id     VARCHAR(36) NOT NULL,
    user_id     VARCHAR(64) NOT NULL,
    grade       INT         NOT NULL,
    reviewed_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_review_time ON learn_review_log (reviewed_at);
