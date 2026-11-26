# ADR-008: CEC走系统事件层、自启用HKCU Run、卸载保留用户数据

**状态**：已接受 ｜ **日期**：2026-11-24

## Context

家庭 HTPC 需要家电化体验（开机直启/遥控器/待机），但 Windows AssignedAccess 限 Pro+UWP；libCEC 需专用适配器；MSI 卸载默认删用户数据。

## Decision

① CEC MVP 不直连硬件，消费系统键盘/媒体键事件（libCEC 直连为 P2 增强，需 Pulse-Eight 适配器）；② 自启写 HKCU Run 键（无需管理员），启动文件夹兜底；③ kiosk 用 GTK 无边框全窗自绘，不用 AssignedAccess；④ MSI 卸载保留 %LOCALAPPDATA% 用户数据，彻底清除走设置页显式动作。

## Consequences

全部为零权限/零额外硬件/零系统版本门槛路径。CEC 双向控制（用遥控关电视等）延后至 P2；屏保用应用内自绘（COM-14）而非系统 .scr。依据：libCEC 官方 Windows 文档、微软启动应用配置文档、SQLite 恢复 API 文档。
