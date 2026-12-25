import { useState } from "react";
import { Copy, X } from "lucide-react";
import { api } from "../api";
import { SERVER_TYPE_LABEL, type InstanceConfig } from "../types";

interface CloneInstanceModalProps {
  source: InstanceConfig;
  onClose: () => void;
  onCloned: (created: InstanceConfig) => void;
}

export function CloneInstanceModal({
  source,
  onClose,
  onCloned,
}: CloneInstanceModalProps) {
  const isVanilla = source.serverType === "vanilla";
  const [newName, setNewName] = useState(`${source.name} のコピー`);
  const [port, setPort] = useState(source.port);
  const [includeMods, setIncludeMods] = useState(!isVanilla);
  const [includeWorld, setIncludeWorld] = useState(false);
  const [cloning, setCloning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleClone = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed) return;
    setCloning(true);
    setError(null);
    try {
      const created = await api.cloneInstance({
        sourceId: source.id,
        newName: trimmed,
        port,
        includeWorld,
        includeMods: isVanilla ? false : includeMods,
      });
      onCloned(created);
    } catch (err) {
      setError(String(err));
      setCloning(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="modal" style={{ maxWidth: 460 }}>
        <div className="modal-header">
          <h2 style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Copy size={17} color="var(--accent)" />
            サーバー複製
          </h2>
          <button
            type="button"
            className="btn btn-sm"
            disabled={cloning}
            onClick={onClose}
            aria-label="閉じる"
          >
            <X size={16} />
          </button>
        </div>

        <form onSubmit={handleClone}>
          <div className="modal-body">
            {error && <div className="banner banner-error">{error}</div>}

            <div className="eula-box" style={{ gap: 6 }}>
              <div style={{ fontWeight: 700, color: "var(--text-primary)" }}>
                {source.name}
              </div>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <span className="badge">
                  {SERVER_TYPE_LABEL[source.serverType]}
                </span>
                <span className="badge">{source.mcVersion}</span>
                <span className="badge">Java {source.javaMajor}</span>
              </div>
            </div>

            <div className="field">
              <label>新しいサーバー名</label>
              <input
                type="text"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                required
                autoFocus
              />
            </div>

            <div className="field">
              <label>ポート</label>
              <input
                type="number"
                min={1024}
                max={65535}
                value={port}
                onChange={(e) => setPort(Number(e.target.value) || 25565)}
              />
            </div>

            {!isVanilla && (
              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={includeMods}
                  onChange={(e) => setIncludeMods(e.target.checked)}
                />
                <span>
                  {source.serverType === "paper" ? "プラグイン" : "Mod"} を引き継ぐ
                </span>
              </label>
            )}

            <label className="toggle-row">
              <input
                type="checkbox"
                checked={includeWorld}
                onChange={(e) => setIncludeWorld(e.target.checked)}
              />
              <span>ワールドデータもコピー</span>
            </label>
          </div>

          <div className="modal-footer">
            <div className="modal-footer-right">
              <button
                type="button"
                className="btn"
                disabled={cloning}
                onClick={onClose}
              >
                キャンセル
              </button>
              <button
                type="submit"
                className="btn btn-primary"
                disabled={cloning || !newName.trim()}
              >
                {cloning ? "複製中..." : "複製"}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
