-- 对齐服务端命名：system → system_name（ADR-014 后统一列名）
ALTER TABLE emulator_profiles RENAME COLUMN system TO system_name;
