import React, { useCallback, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { BlockNoteView } from "@blocknote/mantine";
import "@blocknote/core/fonts/inter.css";
import "@blocknote/mantine/style.css";
import { BlockNoteEditor, PartialBlock } from "@blocknote/core";

type BlockDoc = {
  id: string;
  title: string;
  blocksJson: string;
  contentText?: string;
  version: number;
  updatedAt?: string;
};

const TOKEN_KEY = "hermitix_docs_token";

function on401(): void {
  localStorage.removeItem(TOKEN_KEY);
  location.reload();
}

function api<T>(path: string, init?: RequestInit): Promise<T> {
  const token = localStorage.getItem(TOKEN_KEY) || "";
  return fetch(path, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      Authorization: "Bearer " + token,
      ...(init?.headers || {})
    }
  }).then(async (r) => {
    if (r.status === 401) {
      on401();
      return new Promise<T>(() => {});
    }
    const body = await r.json().catch(() => ({}));
    if (!r.ok || (body && body.code && body.code !== 0)) {
      throw new Error(body?.message || "HTTP " + r.status);
    }
    return body.data as T;
  });
}

function fmtDate(s?: string): string {
  if (!s) return "";
  return s.replace("T", " ").slice(0, 16);
}
function del(path: string): Promise<void> {
  const token = localStorage.getItem(TOKEN_KEY) || "";
  return fetch(path, {
    method: "DELETE",
    headers: { Authorization: "Bearer " + token }
  }).then(async (r) => {
    if (r.status === 401) {
      on401();
      return;
    }
    const body = await r.json().catch(() => ({}));
    if (!r.ok || (body && body.code && body.code !== 0)) {
      throw new Error(body?.message || "HTTP " + r.status);
    }
  });
}

function DocList(props: { onOpen: (id: string) => void; onNew: () => void }) {
  const [docs, setDocs] = useState<BlockDoc[]>([]);
  const [err, setErr] = useState("");
  const load = useCallback(() => {
    api<BlockDoc[]>("/api/docs/block")
      .then((d) => setDocs(Array.isArray(d) ? d : []))
      .catch((e) => setErr(String(e.message || e)));
  }, []);
  useEffect(load, [load]);
  return (
    <div style={{ maxWidth: 720, margin: "40px auto", fontFamily: "system-ui, sans-serif" }}>
      <h1 style={{ fontSize: 22 }}>Hermitix Docs · 块式文档</h1>
      <div style={{ display: "flex", gap: 8, marginBottom: 16 }}>
        <button onClick={props.onNew}>＋ 新建文档</button>
        <button onClick={() => load()}>刷新</button>
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="搜索标题…"
          style={{ padding: "6px 10px", border: "1px solid #cbd5e1", borderRadius: 6, minWidth: 200 }}
        />
      </div>
      {err && <p style={{ color: "#c0392b" }}>{err}</p>}
      {docs.length === 0 && !err && <p style={{ color: "#64748b", padding: "20px 0" }}>{q.trim() ? "没有匹配「" + q.trim() + "」的文档" : "暂无文档——点击「＋ 新建文档」创建第一个"}</p>}
      <ul style={{ listStyle: "none", padding: 0 }}>
        {docs.map((d) => (
          <li
            key={d.id}
            style={{
              padding: "10px 14px",
              border: "1px solid #e2e8f0",
              borderRadius: 8,
              marginBottom: 8,
              display: "flex",
              alignItems: "center",
              gap: 8
            }}
          >
            <span onClick={() => props.onOpen(d.id)} style={{ cursor: "pointer", flex: 1 }}>
              <b>{d.title}</b>
              <span style={{ color: "#64748b", marginLeft: 8, fontSize: 12 }}>
                v{d.version} · {fmtDate(d.updatedAt)}
              </span>
            </span>
            <button
              onClick={() => {
                if (!window.confirm("删除文档「" + d.title + "」？此操作不可撤销。")) return;
                del("/api/docs/block/" + d.id)
                  .then(() => load())
                  .catch((e) => setErr(String(e.message || e)));
              }}
              style={{ color: "#c0392b" }}
              title="删除文档"
            >
              删除
            </button>
          </li>
        ))}
        {!docs.length && !err && <li style={{ color: "#64748b" }}>暂无文档</li>}
      </ul>
    </div>
  );
}

function Editor(props: { docId: string | null; onBack: () => void }) {
  const [createdId, setCreatedId] = useState<string | null>(null);
  const [title, setTitle] = useState("未命名文档");
  const saveBtnRef = useRef<HTMLButtonElement>(null);
  const [doc, setDoc] = useState<BlockDoc | null>(null);
  const [err, setErr] = useState("");
  const [saved, setSaved] = useState("");
  const [tokenReady, setTokenReady] = useState(!!localStorage.getItem(TOKEN_KEY));

  const effectiveId = createdId ?? props.docId;

  useEffect(() => {
    if (doc?.title) setTitle(doc.title);
    (window as any).__docsDirty = false;
  }, [doc?.id]);
  useEffect(() => {
    if (effectiveId) {
      api<BlockDoc>("/api/docs/block/" + effectiveId)
        .then(setDoc)
        .catch((e) => setErr(String(e.message || e)));
    }
  }, [effectiveId]);

  const editor = useMemo(() => {
    let initial: PartialBlock[] = [{ type: "paragraph", content: "" }];
    if (doc?.blocksJson) {
      try {
        const parsed = JSON.parse(doc.blocksJson);
        if (Array.isArray(parsed) && parsed.length) initial = parsed;
      } catch {
        /* fallthrough */
      }
    }
    return BlockNoteEditor.create({ initialContent: initial });
  }, [doc?.id]);

  useEffect(() => {
    const unsub = editor.onChange(() => { (window as any).__docsDirty = true; });
    return () => {
      if (unsub) unsub();
    };
  }, [editor]);
  useEffect(() => {
    const h = (e: BeforeUnloadEvent) => {
      if ((window as any).__docsDirty) {
        e.preventDefault();
        e.returnValue = "";
      }
    };
    window.addEventListener("beforeunload", h);
    return () => window.removeEventListener("beforeunload", h);
  }, []);

  // Ctrl+S / Cmd+S 保存（通用保存手势；此前只能点按钮）
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && (e.key === "s" || e.key === "S")) {
        e.preventDefault();
        saveBtnRef.current?.click();
      }
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  if (!tokenReady) {
    return (
      <div style={{ maxWidth: 480, margin: "60px auto", fontFamily: "system-ui, sans-serif" }}>
        <h2>登录凭据</h2>
        <p style={{ color: "#64748b" }}>输入访问令牌（Bearer Token）后进入编辑器。令牌过期会自动返回本页。</p>
        <input id="token-input" style={{ width: "100%", padding: 8 }} placeholder="Bearer Token" />
        <button
          style={{ marginTop: 10 }}
          onClick={() => {
            const el = document.getElementById("token-input") as HTMLInputElement;
            localStorage.setItem(TOKEN_KEY, el.value.trim());
            setTokenReady(true);
          }}
        >
          保存并继续
        </button>
      </div>
    );
  }

  return (
    <div style={{ maxWidth: 900, margin: "24px auto", fontFamily: "system-ui, sans-serif" }}>
      <div style={{ display: "flex", gap: 8, alignItems: "center", marginBottom: 12 }}>
        <button onClick={props.onBack}>← 返回</button>
        <input value={title} onChange={(e) => { setTitle(e.target.value); (window as any).__docsDirty = true; }} placeholder="文档标题" style={{ flex: 0, minWidth: 200, padding: "4px 8px", fontWeight: 600 }} />
        <span style={{ color: "#16a34a", fontSize: 12 }}>{saved}</span>
        <span style={{ flex: 1 }} />
        <button
          ref={saveBtnRef}
          onClick={async () => {
            const blocks = editor.document;
            const trimmedTitle = title.trim() || "未命名文档";
            const payload = JSON.stringify({
              title: trimmedTitle,
              blocks: blocks,
              version: doc?.version || 1
            });
            try {
              if (effectiveId) {
                const updated = await api<BlockDoc>("/api/docs/block/" + effectiveId, {
                  method: "PUT",
                  body: payload
                });
                if (updated?.version) setDoc((prev) => (prev ? { ...prev, version: updated.version } : prev));
              } else {
                const created = await api<BlockDoc>("/api/docs/block", {
                  method: "POST",
                  body: payload
                });
                setCreatedId(created.id);
                history.replaceState(null, "", "#/doc/" + created.id);
              }
              (window as any).__docsDirty = false;
              setSaved("已保存 " + new Date().toLocaleTimeString());
            } catch (e: any) {
              setSaved("保存失败：" + (e.message || e));
            }
          }}
        >
          保存
        </button>
      </div>
      {err && <p style={{ color: "#c0392b" }}>{err}</p>}
      <BlockNoteView editor={editor} theme="light" />
    </div>
  );
}

function App() {
  const [route, setRoute] = useState<{ view: "list" } | { view: "edit"; docId: string | null }>({
    view: "list"
  });
  useEffect(() => {
    const hash = location.hash;
    const m = hash.match(/^#\/doc\/(.+)$/);
    if (m) setRoute({ view: "edit", docId: m[1] });
  }, []);
  if (route.view === "edit") {
    return <Editor docId={route.docId} onBack={() => {
      if ((window as any).__docsDirty && !window.confirm("有未保存的更改，确定离开？")) return;
      setRoute({ view: "list" });
      history.replaceState(null, "", "#/");
    }} />;
  }
  return (
    <DocList
      onOpen={(id) => { setRoute({ view: "edit", docId: id }); history.replaceState(null, "", "#/doc/" + id); }}
      onNew={() => setRoute({ view: "edit", docId: null })}
    />
  );
}

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
