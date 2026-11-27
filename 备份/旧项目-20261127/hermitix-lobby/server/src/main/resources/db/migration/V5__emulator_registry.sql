-- 模拟器注册表（服务端为数据源）：客户端按 OS/arch 拉取自己平台的集成定义
ALTER TABLE emulator_profile_templates ADD COLUMN arch VARCHAR(16) NOT NULL DEFAULT 'x64';
ALTER TABLE emulator_profile_templates ADD COLUMN backend VARCHAR(32) NOT NULL DEFAULT 'standalone';
ALTER TABLE emulator_profile_templates ADD COLUMN exe_hints TEXT NULL COMMENT 'JSON 数组：本平台常见安装路径提示';
ALTER TABLE emulator_profile_templates ADD COLUMN core_ext VARCHAR(16) NULL COMMENT '核心扩展名 .dll/.so/.dylib';

-- 全局种子：RetroArch 三平台（NES/SNES/GBA/街机等经 libretro core）
INSERT IGNORE INTO emulator_profile_templates(id, user_id, name, system_name, scope, os, arch, backend, args_template, rom_extensions, launch_mode, exe_hints, core_ext) VALUES
('tpl-ra-win', NULL, 'RetroArch', '多系统', 'global', 'windows', 'x64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md;n64;z64', 'retroarch',
 '["C:/Program Files/RetroArch/retroarch.exe", "C:/Program Files (x86)/RetroArch/retroarch.exe", "D:/Emulators/RetroArch/retroarch.exe"]', '.dll'),
('tpl-ra-linux', NULL, 'RetroArch', '多系统', 'global', 'linux', 'x64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md;n64;z64', 'retroarch',
 '["/usr/bin/retroarch", "/usr/local/bin/retroarch", "/snap/bin/retroarch"]', '.so'),
('tpl-ra-mac', NULL, 'RetroArch', '多系统', 'global', 'macos', 'arm64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md', 'retroarch',
 '["/Applications/RetroArch.app/Contents/MacOS/RetroArch"]', '.dylib'),

-- 独立模拟器（各平台安装形态不同）
('tpl-mesen-win', NULL, 'Mesen', 'NES/GB/SMS', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'nes;fds;gb;gbc;sms;gg', 'standalone',
 '["C:/Program Files/Mesen/Mesen.exe", "D:/Emulators/Mesen/Mesen.exe"]', NULL),
('tpl-mame-win', NULL, 'MAME', '街机', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'zip;7z', 'standalone',
 '["C:/mame/mame.exe", "D:/Emulators/mame/mame.exe"]', NULL),
('tpl-mame-linux', NULL, 'MAME', '街机', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'zip;7z', 'standalone',
 '["/usr/games/mame", "/usr/bin/mame"]', NULL),
('tpl-pcsx2-win', NULL, 'PCSX2', 'PS2', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;cue;chd', 'standalone',
 '["C:/Program Files/PCSX2/pcsx2.exe", "D:/Emulators/PCSX2/pcsx2.exe"]', NULL),
('tpl-dolphin-win', NULL, 'Dolphin', 'Wii/GC', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;rvz;wbfs', 'standalone',
 '["C:/Program Files/Dolphin-x64/Dolphin.exe", "D:/Emulators/Dolphin/Dolphin.exe"]', NULL),
('tpl-dolphin-mac', NULL, 'Dolphin', 'Wii/GC', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso;rvz;wbfs', 'standalone',
 '["/Applications/Dolphin.app/Contents/MacOS/Dolphin"]', NULL);