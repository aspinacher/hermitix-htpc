package com.bb_docs.hermitix.server.api.http;

import java.util.regex.Pattern;

/**
 * 名称安全校验（第229轮 Q1 裁决落地）：各域的标签/分类/维度/图库/相册名统一在此拒收
 * 分隔符与路径字符 {@code , ; | / \} 及控制字符——逗号是服务端聚合列（如标签聚合）的分隔符，
 * 名字带了会破坏聚合列；斜杠/反斜杠会成为对象键/目录段，造成路径穿越。
 * 既有存量名均不含这些字符，收紧为纯增量校验，不影响存量数据。
 */
public final class Names {

    /** 禁用字符：逗号 分号 竖线 斜杠 反斜杠 + 控制字符（含换行）。 */
    private static final Pattern UNSAFE = Pattern.compile("[,;|\\/\\\\]|[\\x00-\\x1f]");

    private Names() {
    }

    /** 名称为空或含禁用字符时抛 400 VALIDATION。 */
    public static void requireSafe(String name, String what) {
        if (name == null || name.isEmpty()) {
            throw new ApiException(ErrorCode.VALIDATION, what + "不能为空");
        }
        if (UNSAFE.matcher(name).find()) {
            throw new ApiException(ErrorCode.VALIDATION, what + "含非法字符（, ; | / \\ 与控制字符禁用）: " + name);
        }
    }

    /** 仅校验是否含禁用字符（不抛空名异常），供更新路径复用。 */
    public static boolean isSafe(String name) {
        return name != null && !name.isEmpty() && !UNSAFE.matcher(name).find();
    }
}
