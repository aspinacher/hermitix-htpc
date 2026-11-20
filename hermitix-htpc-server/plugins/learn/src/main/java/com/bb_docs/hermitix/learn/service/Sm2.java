package com.bb_docs.hermitix.learn.service;

import java.time.LocalDateTime;

/**
 * SM-2 简化版调度（LE-2，docs/05）：
 * 评级 0=忘记 1=困难 2=正确 3=简单；ease 百分数（初始 250，下限 130）。
 * 规则：忘记 → interval=1、ease-20；困难 → interval×1.2、ease-5；
 * 正确 → 首次 interval=1，此后 interval×ease/100；简单 → 正确×1.3、ease+15（上限 350）。
 */
public final class Sm2 {

    public static final int EASE_INIT = 250;
    public static final int EASE_MIN = 130;
    public static final int EASE_MAX = 350;
    public static final int FIRST_INTERVAL = 1;

    public record Schedule(int ease, int intervalDays, LocalDateTime dueAt) {
    }

    private Sm2() {
    }

    public static Schedule next(int currentEase, int currentIntervalDays, int grade, LocalDateTime now) {
        int ease = currentEase;
        int interval;
        switch (grade) {
            case 0 -> {
                ease = Math.max(EASE_MIN, ease - 20);
                interval = FIRST_INTERVAL;
            }
            case 1 -> {
                ease = Math.max(EASE_MIN, ease - 5);
                interval = Math.max(1, (int) Math.round(currentIntervalDays <= 0 ? FIRST_INTERVAL : currentIntervalDays * 1.2));
            }
            case 2 -> {
                interval = currentIntervalDays <= 0 ? FIRST_INTERVAL
                        : Math.max(1, (int) Math.round(currentIntervalDays * ease / 100.0));
            }
            case 3 -> {
                ease = Math.min(EASE_MAX, ease + 15);
                interval = currentIntervalDays <= 0
                        ? FIRST_INTERVAL + 1
                        : Math.max(1, (int) Math.round(currentIntervalDays * ease / 100.0 * 1.3));
            }
            default -> throw new IllegalArgumentException("grade 须为 0~3: " + grade);
        }
        return new Schedule(ease, interval, now.plusDays(interval));
    }
}
