package com.bb_docs.hermitix.server.api.spi;

import java.time.LocalDate;

/** 域级日使用时长行（LRN-10 督导时长口径；隐私口径=仅域级秒数，批准提案①；先例 StorageProfileView 同包形态）。 */
public record DomainUsageDaily(LocalDate date, int seconds) {
}
