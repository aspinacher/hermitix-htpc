// vision viewer transform (rule-22 split)
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use crate::timeline::PhotoDto;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

/// 缩放倍率下限（客户端视图态边界；UI 捏合/滚轮承载）。
pub const MIN_ZOOM: f32 = 0.25;

/// 缩放倍率上限（客户端视图态边界）。
pub const MAX_ZOOM: f32 = 8.0;

/// VIS-12 旋转/翻转/缩放/平移=**客户端视图态**（盘点实证：photo 写端点族
/// convert/move/upload 均无 transform 动作——禁臆造写端点）。
/// 会话态仅存于本结构体（刷新即重置；不同步服务端）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewerTransform {
    /// 旋转角度（0/90/180/270；90° 步进归一）。
    pub rotation_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    /// 缩放倍率（1.0=原尺寸；UI 捏合/滚轮承载，clamp [MIN_ZOOM, MAX_ZOOM]）。
    pub zoom: f32,
    /// 平移偏移（缩放后平移；视野比钳制归 UI 渲染层，本结构只累加）。
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for ViewerTransform {
    fn default() -> Self {
        Self::identity()
    }
}

impl ViewerTransform {
    /// 初始视图态（无旋转/翻转/缩放/平移）。
    pub const fn identity() -> Self {
        ViewerTransform {
            rotation_deg: 0,
            flip_h: false,
            flip_v: false,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    /// 顺时针 90°（旋转态 90° 步进归一 %360）。
    pub fn rotate_cw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90) % 360;
    }

    /// 逆时针 90°。
    pub fn rotate_ccw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 270) % 360;
    }

    pub fn toggle_flip_h(&mut self) {
        self.flip_h = !self.flip_h;
    }

    pub fn toggle_flip_v(&mut self) {
        self.flip_v = !self.flip_v;
    }

    /// 缩放（倍率连乘；clamp [MIN_ZOOM, MAX_ZOOM]）。
    /// D21：非有限倍率（NaN/±inf：UI 捏合 0/0 除算等病态输入可达）整体 no-op——
    /// `f32::clamp` 对 NaN 输入返回 NaN（min<=max 断言不救 NaN），一次 NaN 即
    /// 永久污染 zoom 后续全部连乘；inf 则越过钳制语义破坏边界纪律。
    pub fn zoom_by(&mut self, factor: f32) {
        if !factor.is_finite() {
            return;
        }
        let next = self.zoom * factor;
        if next.is_finite() {
            self.zoom = next.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    /// 平移（累加偏移；边界钳制归 UI 渲染层）。
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.pan_x += dx;
        self.pan_y += dy;
    }

    /// 复位（旋转/翻转/缩放/平移全清；VIS-12 会话态重置口）。
    pub fn reset(&mut self) {
        *self = Self::identity();
    }
}
