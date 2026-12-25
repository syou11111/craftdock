import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Check,
  Copy,
  ExternalLink,
  Globe,
  Play,
  Save,
  Share2,
  Square,
} from "lucide-react";
import { api, onPlayitStatus } from "../api";
import {
  SERVER_TYPE_LABEL,
  type InstanceConfig,
  type PlayitStatus,
} from "../types";

interface PortholePanelProps {
  instance: InstanceConfig;
}

type ShareMode = "porthole" | "playit";

const INITIAL_PLAYIT: PlayitStatus = {
  installed: false,
  running: false,
  claimUrl: null,
  tunnels: [],
  logs: [],
};

export function PortholePanel({ instance }: PortholePanelProps) {
  const [mode, setMode] = useState<ShareMode>("porthole");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const [playit, setPlayit] = useState<PlayitStatus>(INITIAL_PLAYIT);
  const [playitBusy, setPlayitBusy] = useState(false);
  const [playitError, setPlayitError] = useState<string | null>(null);
  const [manualAddr, setManualAddr] = useState("");
  const [showLogs, setShowLogs] = useState(false);

  useEffect(() => {
    api.getPlayitStatus().then(setPlayit).catch(() => {});
    api
      .getAppConfig()
      .then((cfg) => setManualAddr(cfg.playitPublicAddress ?? ""))
      .catch(() => {});

    let unlisten: (() => void) | undefined;
    onPlayitStatus((s) => setPlayit(s)).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const isBedrock = instance.serverType === "bedrock";
  const hasGeyser = instance.serverType === "paper" && instance.geyserEnabled;
  const address = `127.0.0.1:${instance.port}`;
  const protocolLabel = isBedrock
    ? "TCP + UDP"
    : hasGeyser
    ? "TCP + UDP 19132"
    : "TCP";
  const inviteText = hasGeyser
    ? `${instance.name}\n${instance.mcVersion} (Paper + Geyser)\nJava: ${address}\n統合版: 127.0.0.1:19132`
    : `${instance.name}\n${instance.mcVersion} (${SERVER_TYPE_LABEL[instance.serverType]})\n${address}`;

  const activePublicAddr =
    playit.tunnels[0] ?? (manualAddr.trim() ? manualAddr.trim() : "");

  const copyText = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => {
        setCopiedKey((prev) => (prev === key ? null : prev));
      }, 1500);
    } catch {
      // ignore
    }
  };

  const handleStartPlayit = async () => {
    setPlayitBusy(true);
    setPlayitError(null);
    try {
      const next = await api.startPlayit();
      setPlayit(next);
    } catch (e) {
      setPlayitError(String(e));
    } finally {
      setPlayitBusy(false);
    }
  };

  const handleStopPlayit = async () => {
    setPlayitBusy(true);
    setPlayitError(null);
    try {
      const next = await api.stopPlayit();
      setPlayit(next);
    } catch (e) {
      setPlayitError(String(e));
    } finally {
      setPlayitBusy(false);
    }
  };

  const handleSaveManualAddr = async () => {
    try {
      const current = await api.getAppConfig();
      await api.saveAppConfig({
        ...current,
        playitPublicAddress: manualAddr.trim() || null,
      });
      setCopiedKey("saved");
      window.setTimeout(() => {
        setCopiedKey((prev) => (prev === "saved" ? null : prev));
      }, 1500);
    } catch (e) {
      setPlayitError(String(e));
    }
  };

  return (
    <section
      className="porthole-card"
      style={{ flexDirection: "column", alignItems: "stretch", gap: 12 }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 12,
          flexWrap: "wrap",
        }}
      >
        <div className="subtab-group" style={{ padding: 3 }}>
          <button
            type="button"
            className={`subtab-btn ${mode === "porthole" ? "active" : ""}`}
            style={{ padding: "5px 12px", fontSize: 12.5 }}
            onClick={() => setMode("porthole")}
          >
            <Share2 size={13} />
            Porthole
          </button>
          <button
            type="button"
            className={`subtab-btn ${mode === "playit" ? "active" : ""}`}
            style={{ padding: "5px 12px", fontSize: 12.5 }}
            onClick={() => setMode("playit")}
          >
            <Globe size={13} />
            playit.gg
            {playit.running && <span className="status-dot running" style={{ width: 7, height: 7 }} />}
          </button>
        </div>

        {mode === "porthole" ? (
          <div className="porthole-actions">
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => copyText("addr", address)}
            >
              {copiedKey === "addr" ? <Check size={14} /> : <Copy size={14} />}
              {copiedKey === "addr" ? "コピー済" : "アドレスコピー"}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => copyText("invite", inviteText)}
            >
              {copiedKey === "invite" ? <Check size={14} /> : <Copy size={14} />}
              {copiedKey === "invite" ? "コピー済" : "招待文コピー"}
            </button>
          </div>
        ) : (
          <div className="porthole-actions">
            {!playit.running ? (
              <button
                type="button"
                className="btn btn-primary btn-sm"
                disabled={playitBusy}
                onClick={handleStartPlayit}
              >
                <Play size={13} />
                {playitBusy
                  ? playit.installed
                    ? "起動中..."
                    : "取得・起動中..."
                  : playit.installed
                  ? "playit 開始"
                  : "導入して開始"}
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-danger btn-sm"
                disabled={playitBusy}
                onClick={handleStopPlayit}
              >
                <Square size={13} />
                停止
              </button>
            )}
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => openUrl("https://playit.gg/account/tunnels")}
            >
              <ExternalLink size={13} />
              ダッシュボード
            </button>
          </div>
        )}
      </div>

      {mode === "porthole" ? (
        <div className="porthole-items">
          <span>
            ポート <span className="code-chip">{instance.port}</span>
          </span>
          <span>
            プロトコル <span className="code-chip">{protocolLabel}</span>
          </span>
          <span>
            接続先 <span className="code-chip">{address}</span>
          </span>
          {hasGeyser && (
            <span>
              統合版 <span className="code-chip">127.0.0.1:19132</span>
            </span>
          )}
        </div>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {playitError && <div className="banner banner-error">{playitError}</div>}

          {playit.claimUrl && (
            <div className="banner banner-info">
              <span>初回認証が必要です</span>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => openUrl(playit.claimUrl!)}
              >
                <ExternalLink size={13} />
                認証ページを開く
              </button>
            </div>
          )}

          <div className="porthole-items">
            <span>
              ローカル対象{" "}
              <span className="code-chip">
                127.0.0.1:{instance.port} ({protocolLabel})
              </span>
            </span>
            {activePublicAddr && (
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => copyText("pub", activePublicAddr)}
              >
                {copiedKey === "pub" ? <Check size={13} /> : <Copy size={13} />}
                {activePublicAddr}
              </button>
            )}
          </div>

          <div className="webhook-row">
            <input
              type="text"
              placeholder="公開アドレス"
              value={manualAddr}
              onChange={(e) => setManualAddr(e.target.value)}
              style={{
                background: "var(--bg-input)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius-sm)",
                color: "var(--text-primary)",
                padding: "6px 10px",
                fontSize: 12.5,
              }}
            />
            <button
              type="button"
              className="btn btn-sm"
              onClick={handleSaveManualAddr}
            >
              {copiedKey === "saved" ? <Check size={13} /> : <Save size={13} />}
              {copiedKey === "saved" ? "保存済" : "保存"}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setShowLogs((v) => !v)}
            >
              {showLogs ? "ログを閉じる" : "ログ"}
            </button>
          </div>

          {showLogs && (
            <div
              className="eula-box"
              style={{
                maxHeight: 150,
                overflowY: "auto",
                fontFamily: "var(--font-mono)",
                fontSize: 11.5,
                gap: 2,
              }}
            >
              {playit.logs.length === 0 ? (
                <span>ログなし</span>
              ) : (
                playit.logs.map((line, i) => <div key={i}>{line}</div>)
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
