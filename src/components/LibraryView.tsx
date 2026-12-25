import { useCallback, useEffect, useRef, useState } from "react";
import {
  Database,
  KeyRound,
  Library,
  Puzzle,
  Save,
  Send,
  Settings,
  Trash2,
  Upload,
} from "lucide-react";
import { api } from "../api";
import {
  SERVER_TYPE_LABEL,
  type LibraryOverview,
  type ModSide,
  type ServerType,
} from "../types";

interface LibraryViewProps {
  onNotify: (type: "error" | "info" | "success", text: string) => void;
}

type LibTab = "mods" | "servers" | "templates";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function sideLabel(serverSide: ModSide, clientSide: ModSide): string {
  const s = serverSide !== "unsupported";
  const c = clientSide !== "unsupported";
  if (s && c) return "両方";
  if (s) return "サーバーのみ";
  if (c) return "クライアントのみ";
  return "不明";
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunk = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

const KIND_LABEL: Record<string, string> = {
  server: "サーバー",
  loader: "ローダー",
  java: "Java",
};

export function LibraryView({ onNotify }: LibraryViewProps) {
  const [tab, setTab] = useState<LibTab>("mods");
  const [overview, setOverview] = useState<LibraryOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const [dragging, setDragging] = useState(false);
  const [uploadMcVersion, setUploadMcVersion] = useState("");
  const [uploadServerType, setUploadServerType] = useState<ServerType | "">("");
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [defaultWebhook, setDefaultWebhook] = useState("");
  const [cfApiKey, setCfApiKey] = useState("");
  const [testingWebhook, setTestingWebhook] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const [ov, cfg] = await Promise.all([
        api.getLibraryOverview(),
        api.getAppConfig(),
      ]);
      setOverview(ov);
      setDefaultWebhook(cfg.defaultDiscordWebhookUrl ?? "");
      setCfApiKey(cfg.curseforgeApiKey ?? "");
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const importFiles = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    const files = Array.from(fileList).filter((f) =>
      f.name.toLowerCase().endsWith(".jar")
    );
    if (files.length === 0) {
      onNotify("error", ".jar ファイルを選択してください");
      return;
    }

    setBusy(true);
    try {
      for (const file of files) {
        const buf = await file.arrayBuffer();
        const b64 = arrayBufferToBase64(buf);
        await api.addLocalModToLibrary(
          file.name,
          b64,
          "required",
          uploadServerType === "paper" ? "unsupported" : "required",
          uploadMcVersion.trim() || null,
          uploadServerType || null
        );
      }
      await refresh();
      onNotify("success", `${files.length} 件登録しました`);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteMod = async (modId: string) => {
    setBusy(true);
    try {
      await api.deleteLibraryMod(modId);
      await refresh();
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteServer = async (kind: string, key: string) => {
    const ok = window.confirm(`${key} を削除しますか？`);
    if (!ok) return;
    setBusy(true);
    try {
      const next = await api.deleteLibraryServerItem(kind, key);
      setOverview(next);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteTemplate = async (kind: "ops" | "whitelist") => {
    const ok = window.confirm(`${kind}.json を削除しますか？`);
    if (!ok) return;
    setBusy(true);
    try {
      await api.deleteLibraryTemplate(kind);
      await refresh();
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveCommonConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const current = await api.getAppConfig();
      await api.saveAppConfig({
        ...current,
        curseforgeApiKey: cfApiKey.trim() || null,
        defaultDiscordWebhookUrl: defaultWebhook.trim() || null,
      });
      onNotify("success", "共通設定を保存しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleTestWebhook = async () => {
    if (!defaultWebhook.trim()) return;
    setTestingWebhook(true);
    try {
      await api.testDiscordWebhook(defaultWebhook.trim());
      onNotify("success", "Discord へテスト送信しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setTestingWebhook(false);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      <header className="server-header">
        <div className="server-title-group">
          <div className="server-title-row">
            <Library size={22} color="var(--accent)" />
            <h1 className="server-title">共有ライブラリ</h1>
            {overview && (
              <span className="badge">{formatBytes(overview.totalSizeBytes)}</span>
            )}
          </div>
        </div>
      </header>

      <nav className="tabs">
        <button
          type="button"
          className={`tab-btn ${tab === "mods" ? "active" : ""}`}
          onClick={() => setTab("mods")}
        >
          <Puzzle size={15} />
          Mod / プラグイン ({overview?.mods.length ?? 0})
        </button>
        <button
          type="button"
          className={`tab-btn ${tab === "servers" ? "active" : ""}`}
          onClick={() => setTab("servers")}
        >
          <Database size={15} />
          サーバー・Java ({overview?.servers.length ?? 0})
        </button>
        <button
          type="button"
          className={`tab-btn ${tab === "templates" ? "active" : ""}`}
          onClick={() => setTab("templates")}
        >
          <Settings size={15} />
          テンプレート・共通設定
        </button>
      </nav>

      {loading || !overview ? (
        <div className="card">読み込み中...</div>
      ) : tab === "mods" ? (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
            <input
              type="text"
              placeholder="MCバージョン"
              value={uploadMcVersion}
              onChange={(e) => setUploadMcVersion(e.target.value)}
              style={{
                width: 140,
                background: "var(--bg-input)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius-sm)",
                color: "var(--text-primary)",
                padding: "7px 10px",
              }}
            />
            <select
              value={uploadServerType}
              onChange={(e) =>
                setUploadServerType(e.target.value as ServerType | "")
              }
              style={{
                background: "var(--bg-input)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius-sm)",
                color: "var(--text-primary)",
                padding: "7px 10px",
              }}
            >
              <option value="">ローダー未指定</option>
              <option value="paper">Paper</option>
              <option value="fabric">Fabric</option>
              <option value="forge">Forge</option>
              <option value="neoforge">NeoForge</option>
            </select>
          </div>

          <div
            className={`dropzone ${dragging ? "dragging" : ""}`}
            onDragOver={(e) => {
              e.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragging(false);
              importFiles(e.dataTransfer.files);
            }}
          >
            <Upload size={15} />
            <span>.jar をドロップ</span>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => fileInputRef.current?.click()}
            >
              ファイル選択
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept=".jar"
              multiple
              hidden
              onChange={(e) => {
                importFiles(e.target.files);
                e.target.value = "";
              }}
            />
          </div>

          {overview.mods.length === 0 ? (
            <div style={{ padding: "24px 0", textAlign: "center", color: "var(--text-muted)" }}>
              登録なし
            </div>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>名前</th>
                    <th>対応</th>
                    <th>区分</th>
                    <th>サイズ</th>
                    <th style={{ textAlign: "right" }}>操作</th>
                  </tr>
                </thead>
                <tbody>
                  {overview.mods.map((m) => (
                    <tr key={m.id}>
                      <td>
                        <div style={{ fontWeight: 600 }}>{m.title}</div>
                        <div
                          style={{
                            fontSize: 11.5,
                            color: "var(--text-muted)",
                            fontFamily: "var(--font-mono)",
                          }}
                        >
                          {m.filename}
                        </div>
                      </td>
                      <td>
                        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                          {m.serverType && (
                            <span className="badge">
                              {SERVER_TYPE_LABEL[m.serverType]}
                            </span>
                          )}
                          {m.mcVersion && (
                            <span className="badge">{m.mcVersion}</span>
                          )}
                        </div>
                      </td>
                      <td>
                        <span className="badge">
                          {sideLabel(m.serverSide, m.clientSide)}
                        </span>
                      </td>
                      <td>{formatBytes(m.sizeBytes)}</td>
                      <td>
                        <div className="table-actions">
                          <button
                            type="button"
                            className="btn btn-sm btn-danger"
                            disabled={busy}
                            onClick={() => handleDeleteMod(m.id)}
                          >
                            <Trash2 size={13} />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      ) : tab === "servers" ? (
        <div className="card">
          {overview.servers.length === 0 ? (
            <div style={{ padding: "24px 0", textAlign: "center", color: "var(--text-muted)" }}>
              保存なし
            </div>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>種別</th>
                    <th>名前</th>
                    <th>サイズ</th>
                    <th style={{ textAlign: "right" }}>操作</th>
                  </tr>
                </thead>
                <tbody>
                  {overview.servers.map((s) => (
                    <tr key={`${s.kind}-${s.key}`}>
                      <td>
                        <span className="badge">{KIND_LABEL[s.kind] ?? s.kind}</span>
                      </td>
                      <td style={{ fontFamily: "var(--font-mono)", fontSize: 12.5 }}>
                        {s.label}
                      </td>
                      <td>{formatBytes(s.sizeBytes)}</td>
                      <td>
                        <div className="table-actions">
                          <button
                            type="button"
                            className="btn btn-sm btn-danger"
                            disabled={busy}
                            onClick={() => handleDeleteServer(s.kind, s.key)}
                          >
                            <Trash2 size={13} />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
          <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <h3 className="form-section-title" style={{ marginBottom: 0 }}>
              共有テンプレート
            </h3>
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>ファイル</th>
                    <th>状態</th>
                    <th style={{ textAlign: "right" }}>操作</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td style={{ fontFamily: "var(--font-mono)" }}>ops.json</td>
                    <td>
                      {overview.templates.hasOps
                        ? `${overview.templates.opsCount} 件`
                        : "未保存"}
                    </td>
                    <td>
                      <div className="table-actions">
                        <button
                          type="button"
                          className="btn btn-sm btn-danger"
                          disabled={!overview.templates.hasOps || busy}
                          onClick={() => handleDeleteTemplate("ops")}
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    </td>
                  </tr>
                  <tr>
                    <td style={{ fontFamily: "var(--font-mono)" }}>whitelist.json</td>
                    <td>
                      {overview.templates.hasWhitelist
                        ? `${overview.templates.whitelistCount} 件`
                        : "未保存"}
                    </td>
                    <td>
                      <div className="table-actions">
                        <button
                          type="button"
                          className="btn btn-sm btn-danger"
                          disabled={!overview.templates.hasWhitelist || busy}
                          onClick={() => handleDeleteTemplate("whitelist")}
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>

          <form
            className="card"
            onSubmit={handleSaveCommonConfig}
            style={{ display: "flex", flexDirection: "column", gap: 14 }}
          >
            <h3 className="form-section-title" style={{ marginBottom: 0 }}>
              共通設定
            </h3>
            <div className="field">
              <label>共通 Discord Webhook URL</label>
              <div className="webhook-row">
                <input
                  type="text"
                  placeholder="https://discord.com/api/webhooks/..."
                  value={defaultWebhook}
                  onChange={(e) => setDefaultWebhook(e.target.value)}
                />
                <button
                  type="button"
                  className="btn"
                  disabled={!defaultWebhook.trim() || testingWebhook}
                  onClick={handleTestWebhook}
                >
                  <Send size={14} />
                  テスト
                </button>
              </div>
            </div>

            <div className="field">
              <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
                <KeyRound size={14} />
                CurseForge API キー
              </label>
              <input
                type="password"
                value={cfApiKey}
                onChange={(e) => setCfApiKey(e.target.value)}
              />
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end" }}>
              <button type="submit" className="btn btn-primary" disabled={busy}>
                <Save size={15} />
                保存
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
