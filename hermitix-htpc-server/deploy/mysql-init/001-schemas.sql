-- P0-08：库初始化（O-4 schema 分区：公共 hermitix_server + 每业务插件独立 schema）
CREATE DATABASE IF NOT EXISTS hermitix_server CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE DATABASE IF NOT EXISTS hermitix_lobby CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE DATABASE IF NOT EXISTS hermitix_media CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
GRANT ALL PRIVILEGES ON `hermitix_server`.* TO 'hermitix'@'%';
GRANT ALL PRIVILEGES ON `hermitix_lobby`.* TO 'hermitix'@'%';
GRANT ALL PRIVILEGES ON `hermitix_media`.* TO 'hermitix'@'%';
FLUSH PRIVILEGES;
