-- library_items 软删列（E9 查询层需要）
ALTER TABLE library_items ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
