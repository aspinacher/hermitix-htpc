package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.apache.ibatis.session.Configuration;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;

/**
 * mapper 注册缺失断言（FP-C34 保障，吸取 media M-2 教训：
 * UserMapper/RememberTokenMapper 未 addMapper，运行期 getMapper 抛 BindingException）。
 * 启动期一次性校验全部声明 mapper 已注册，缺失即快速失败 INTERNAL。
 */
public final class MapperGuard {

    private MapperGuard() {
    }

    public static void assertAllRegistered(Configuration configuration, Collection<Class<?>> declaredMappers) {
        List<String> missing = new ArrayList<>();
        for (Class<?> mapper : declaredMappers) {
            if (mapper == null) {
                continue;
            }
            if (!configuration.hasMapper(mapper)) {
                missing.add(mapper.getName());
            }
        }
        if (!missing.isEmpty()) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "data-plugin: 以下 mapper 未注册（须在启动期 addMapper）："
                            + String.join(", ", missing));
        }
    }
}
