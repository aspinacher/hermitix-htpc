package com.bb_docs.hermitix.server.http;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class ApiExceptionTest {
    @Test
    void factoryStatusAndCodes() {
        assertEquals(401, ApiException.unauthorized().getStatus());
        assertEquals(403, ApiException.forbidden().getStatus());
        assertEquals(404, ApiException.notFound("x").getStatus());
        assertEquals(409, ApiException.conflict("x").getStatus());
        assertEquals(422, ApiException.validation("x").getStatus());
        assertEquals(429, ApiException.rateLimited().getStatus());
        assertEquals(502, ApiException.external("x").getStatus());
    }
}