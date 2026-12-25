import { useCallback, useEffect, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { api } from "../api";
import type { BedrockAddonEntry } from "../types";

interface BedrockAddonsPanelProps {
  instanceId: string;
  onNotify: (type: "error" | "info" | "success", text: string) => void;
}

export function BedrockAddonsPanel({
  instanceId,
  onNotify,
}: BedrockAddonsPanelProps) {
  const [addons, setAddons] = useState<BedrockAddonEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const list = await api.listBedrockAddons(instanceId);
      setAddons(list);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setLoading(false);
    }
  }, [instanceId, onNotify]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const handleAdd = async () => {
    try {
      const paths = await api.pickBedrockAddonFiles();
      if (!paths || paths.length === 0) return;
      setBusy(true);
      const next = await api.installBedrockAddons(instanceId, paths);
      setAddons(next);
      onNotify("success", "アドオンを追加しました");
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleToggle = async (a: BedrockAddonEntry) => {
    setBusy(true);
    try {
      const next = await api.toggleBedrockAddon(
        instanceId,
        a.packType,
        a.uuid,
        !a.enabled
      );
      setAddons(next);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRemove = async (a: BedrockAddonEntry) => {
    setBusy(true);
    try {
      const next = await api.removeBedrockAddon(instanceId, a.packType, a.uuid);
      setAddons(next);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 10,
          flexWrap: "wrap",
        }}
      >
        <h3 className="form-section-title" style={{ marginBottom: 0 }}>
          アドオン ({addons.length})
        </h3>
        <button
          type="button"
          className="btn btn-primary btn-sm"
          disabled={busy}
          onClick={handleAdd}
        >
          <Plus size={14} />
          {busy ? "追加中..." : ".mcaddon / .mcpack 追加"}
        </button>
      </div>

      {loading ? (
        <div style={{ padding: "20px 0", textAlign: "center", color: "var(--text-muted)" }}>
          読み込み中...
        </div>
      ) : addons.length === 0 ? (
        <div style={{ padding: "24px 0", textAlign: "center", color: "var(--text-muted)" }}>
          アドオンなし
        </div>
      ) : (
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th style={{ width: 64 }}>有効</th>
                <th>名前</th>
                <th>種別</th>
                <th>バージョン</th>
                <th style={{ textAlign: "right" }}>操作</th>
              </tr>
            </thead>
            <tbody>
              {addons.map((a) => (
                <tr key={`${a.packType}-${a.uuid}`}>
                  <td>
                    <input
                      type="checkbox"
                      checked={a.enabled}
                      disabled={busy}
                      onChange={() => handleToggle(a)}
                      style={{ accentColor: "var(--accent)", width: 16, height: 16 }}
                    />
                  </td>
                  <td>
                    <div style={{ fontWeight: 600 }}>{a.name}</div>
                    <div
                      style={{
                        fontSize: 11,
                        color: "var(--text-muted)",
                        fontFamily: "var(--font-mono)",
                      }}
                    >
                      {a.uuid}
                    </div>
                  </td>
                  <td>
                    <span className="badge">
                      {a.packType === "behavior" ? "ビヘイビア" : "リソース"}
                    </span>
                  </td>
                  <td style={{ fontFamily: "var(--font-mono)", fontSize: 12.5 }}>
                    {a.version.join(".")}
                  </td>
                  <td>
                    <div className="table-actions">
                      <button
                        type="button"
                        className="btn btn-sm btn-danger"
                        disabled={busy}
                        onClick={() => handleRemove(a)}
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
  );
}
