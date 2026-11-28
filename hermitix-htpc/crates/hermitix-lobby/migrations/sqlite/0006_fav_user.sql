-- favorites 补 user_id 列（E9 收藏切换需要）
ALTER TABLE favorites ADD COLUMN user_id TEXT;
