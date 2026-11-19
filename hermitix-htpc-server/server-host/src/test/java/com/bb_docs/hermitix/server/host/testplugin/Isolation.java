package com.bb_docs.hermitix.server.host.testplugin;

/** 类加载隔离测试用：类字节被复制进插件目录 A，目录 B 不含它（只存在于父加载器）。 */
public class Isolation {

    public static final String MARKER = "from-parent";
}
