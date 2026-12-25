import { useEffect, useMemo, useState } from "react";
import { Copy, Download, Save, Send, Upload } from "lucide-react";
import { api } from "../api";
import {
  SERVER_TYPE_LABEL,
  type InstanceConfig,
  type ServerProperties,
  type SystemMemoryInfo,
} from "../types";

interface SettingsTabProps {
  instance: InstanceConfig;
  allInstances: InstanceConfig[];
  properties: ServerProperties | null;
  systemMemory: SystemMemoryInfo;
  isThisRunning: boolean;
  onSaveInstance: (req: {
    id: string;
    name: string;
    port: number;
    memoryMb: number;
    autoBackup: boolean;
    discordWebhookUrl: string | null;
  }) => Promise<void>;
  onSaveProperties: (props: ServerProperties) => Promise<void>;
  onNotify: (type: "error" | "info" | "success", text: string) => void;
}

export function SettingsTab({
  instance,
  allInstances,
  properties,
  systemMemory,
  isThisRunning,
  onSaveInstance,
  onSaveProperties,
  onNotify,
}: SettingsTabProps) {
  const [name, setName] = useState(instance.name);
  const [port, setPort] = useState(instance.port);
  const [memoryMb, setMemoryMb] = useState(instance.memoryMb);
  const [autoBackup, setAutoBackup] = useState(instance.autoBackup);
  const [webhookUrl, setWebhookUrl] = useState(instance.discordWebhookUrl ?? "");
  const [defaultWebhookUrl, setDefaultWebhookUrl] = useState("");
  const [props, setProps] = useState<ServerProperties | null>(properties);
  const [saving, setSaving] = useState(false);
  const [testingWebhook, setTestingWebhook] = useState(false);
  const [savingCommonWebhook, setSavingCommonWebhook] = useState(false);

  const isBedrock = instance.serverType === "bedrock";
  const otherInstances = useMemo(
    () =>
      allInstances.filter(
        (i) =>
          i.id !== instance.id &&
          (isBedrock
            ? i.serverType === "bedrock"
            : i.serverType !== "bedrock")
      ),
    [allInstances, instance.id, isBedrock]
  );
  const [copySourceId, setCopySourceId] = useState("");
  const [copyOps, setCopyOps] = useState(true);
  const [copyWhitelist, setCopyWhitelist] = useState(true);
  const [copyModConfigs, setCopyModConfigs] = useState(true);
  const [copyingData, setCopyingData] = useState(false);

  const [tplOps, setTplOps] = useState(true);
  const [tplWhitelist, setTplWhitelist] = useState(true);
  const [tplBusy, setTplBusy] = useState(false);

  useEffect(() => {
    setName(instance.name);
    setPort(instance.port);
    setMemoryMb(instance.memoryMb);
    setAutoBackup(instance.autoBackup);
    setWebhookUrl(instance.discordWebhookUrl ?? "");
  }, [instance]);

  useEffect(() => {
    api.getAppConfig().then((cfg) => {
      setDefaultWebhookUrl(cfg.defaultDiscordWebhookUrl ?? "");
    });
  }, []);

  useEffect(() => {
    setProps(properties);
  }, [properties]);

  useEffect(() => {
    if (otherInstances.length === 0) {
      setCopySourceId("");
      return;
    }
    setCopySourceId((prev) =>
      otherInstances.some((i) => i.id === prev) ? prev : otherInstances[0].id
    );
  }, [otherInstances]);

  const maxSliderMb = Math.max(
    4096,
    Math.min(16384, Math.floor((systemMemory.totalMb * 0.75) / 512) * 512)
  );

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!props) return;
    setSaving(true);
    try {
      await onSaveInstance({
        id: instance.id,
        name,
        port,
        memoryMb,
        autoBackup,
        discordWebhookUrl: webhookUrl.trim() || null,
      });
      await onSaveProperties({
        ...props,
        serverPort: port,
      });
    } finally {
      setSaving(false);
    }
  };

  const handleTestWebhook = async (targetUrl: string) => {
    if (!targetUrl.trim()) return;
    setTestingWebhook(true);
    try {
      await api.testDiscordWebhook(targetUrl.trim());
      onNotify("success", "Discord へテスト送信しました");
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setTestingWebhook(false);
    }
  };

  const handleSaveCommonWebhook = async () => {
    setSavingCommonWebhook(true);
    try {
      const current = await api.getAppConfig();
      await api.saveAppConfig({
        ...current,
        defaultDiscordWebhookUrl: defaultWebhookUrl.trim() || null,
      });
      onNotify("success", "共通 Webhook を保存しました");
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setSavingCommonWebhook(false);
    }
  };

  const handleCopyServerData = async () => {
    if (!copySourceId || (!copyOps && !copyWhitelist && !copyModConfigs)) return;
    setCopyingData(true);
    try {
      const copied = await api.copyServerData({
        targetId: instance.id,
        sourceId: copySourceId,
        copyOps,
        copyWhitelist,
        copyModConfigs,
      });
      onNotify("success", `引き継ぎ完了: ${copied.join(", ")}`);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setCopyingData(false);
    }
  };

  const handleSaveTemplates = async () => {
    if (!tplOps && !tplWhitelist) return;
    setTplBusy(true);
    try {
      const saved = await api.saveTemplatesFromInstance(
        instance.id,
        tplOps,
        tplWhitelist
      );
      onNotify("success", `ライブラリへ保存: ${saved.join(", ")}`);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setTplBusy(false);
    }
  };

  const handleApplyTemplates = async () => {
    if (!tplOps && !tplWhitelist) return;
    setTplBusy(true);
    try {
      const applied = await api.applyTemplatesToInstance(
        instance.id,
        tplOps,
        tplWhitelist
      );
      onNotify("success", `ライブラリから適用: ${applied.join(", ")}`);
    } catch (e) {
      onNotify("error", String(e));
    } finally {
      setTplBusy(false);
    }
  };

  if (!props) {
    return <div className="card">読み込み中...</div>;
  }

  return (
    <form
      onSubmit={handleSave}
      style={{ display: "flex", flexDirection: "column", gap: 16 }}
    >
      {isThisRunning && (
        <div className="banner banner-info">
          変更の反映には再起動が必要です。
        </div>
      )}

      <div className="card">
        <h3 className="form-section-title">起動・通知</h3>
        <div className="form-grid">
          <div className="field">
            <label>サーバー名</label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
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

          {!isBedrock && (
            <div className="field full">
              <label>
                メモリ割り当て: <strong>{memoryMb} MB</strong>
              </label>
              <div className="range-row">
                <span style={{ fontSize: 12, color: "var(--text-muted)" }}>
                  1024 MB
                </span>
                <input
                  type="range"
                  min={1024}
                  max={maxSliderMb}
                  step={512}
                  value={Math.min(Math.max(memoryMb, 1024), maxSliderMb)}
                  onChange={(e) => setMemoryMb(Number(e.target.value))}
                />
                <span style={{ fontSize: 12, color: "var(--text-muted)" }}>
                  {maxSliderMb} MB
                </span>
              </div>
            </div>
          )}

          <div className="field full">
            <label>Discord Webhook（このサーバー専用）</label>
            <div className="webhook-row">
              <input
                type="text"
                placeholder="https://discord.com/api/webhooks/..."
                value={webhookUrl}
                onChange={(e) => setWebhookUrl(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                disabled={!webhookUrl.trim() || testingWebhook}
                onClick={() => handleTestWebhook(webhookUrl)}
              >
                <Send size={14} />
                テスト
              </button>
            </div>
          </div>

          <div className="field full">
            <label>Discord Webhook（全サーバー共通）</label>
            <div className="webhook-row">
              <input
                type="text"
                placeholder="https://discord.com/api/webhooks/..."
                value={defaultWebhookUrl}
                onChange={(e) => setDefaultWebhookUrl(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                disabled={savingCommonWebhook}
                onClick={handleSaveCommonWebhook}
              >
                <Save size={14} />
                共通保存
              </button>
              <button
                type="button"
                className="btn"
                disabled={!defaultWebhookUrl.trim() || testingWebhook}
                onClick={() => handleTestWebhook(defaultWebhookUrl)}
              >
                <Send size={14} />
                テスト
              </button>
            </div>
          </div>

          <div className="field full">
            <label className="toggle-row">
              <input
                type="checkbox"
                checked={autoBackup}
                onChange={(e) => setAutoBackup(e.target.checked)}
              />
              <span>起動前に自動バックアップ</span>
            </label>
          </div>
        </div>
      </div>

      {!isBedrock && (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <h3 className="form-section-title" style={{ marginBottom: 0 }}>
            共有ライブラリ（テンプレート）
          </h3>
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
            <label className="toggle-row" style={{ flex: 1, minWidth: 150 }}>
              <input
                type="checkbox"
                checked={tplOps}
                onChange={(e) => setTplOps(e.target.checked)}
              />
              <span>ops.json</span>
            </label>
            <label className="toggle-row" style={{ flex: 1, minWidth: 150 }}>
              <input
                type="checkbox"
                checked={tplWhitelist}
                onChange={(e) => setTplWhitelist(e.target.checked)}
              />
              <span>whitelist.json</span>
            </label>
            <button
              type="button"
              className="btn"
              disabled={tplBusy || (!tplOps && !tplWhitelist)}
              onClick={handleSaveTemplates}
            >
              <Upload size={14} />
              ライブラリへ保存
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={tplBusy || (!tplOps && !tplWhitelist)}
              onClick={handleApplyTemplates}
            >
              <Download size={14} />
              ライブラリから適用
            </button>
          </div>
        </div>
      )}

      {otherInstances.length > 0 && (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <h3 className="form-section-title" style={{ marginBottom: 0 }}>
            他サーバーから引き継ぎ
          </h3>
          <div className="webhook-row">
            <select
              value={copySourceId}
              onChange={(e) => setCopySourceId(e.target.value)}
              style={{
                flex: 1,
                background: "var(--bg-input)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius-sm)",
                color: "var(--text-primary)",
                padding: "8px 10px",
              }}
            >
              {otherInstances.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.name} ({SERVER_TYPE_LABEL[o.serverType]} {o.mcVersion})
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn"
              disabled={copyingData || (!copyOps && !copyWhitelist && !copyModConfigs)}
              onClick={handleCopyServerData}
            >
              <Copy size={14} />
              {copyingData ? "コピー中..." : "コピー"}
            </button>
          </div>
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
            <label className="toggle-row" style={{ flex: 1, minWidth: 160 }}>
              <input
                type="checkbox"
                checked={copyOps}
                onChange={(e) => setCopyOps(e.target.checked)}
              />
              <span>ops.json</span>
            </label>
            <label className="toggle-row" style={{ flex: 1, minWidth: 160 }}>
              <input
                type="checkbox"
                checked={copyWhitelist}
                onChange={(e) => setCopyWhitelist(e.target.checked)}
              />
              <span>whitelist.json</span>
            </label>
            <label className="toggle-row" style={{ flex: 1, minWidth: 160 }}>
              <input
                type="checkbox"
                checked={copyModConfigs}
                onChange={(e) => setCopyModConfigs(e.target.checked)}
              />
              <span>config/</span>
            </label>
          </div>
        </div>
      )}

      <div className="card">
        <h3 className="form-section-title">server.properties</h3>
        <div className="form-grid">
          <div className="field full">
            <label>MOTD</label>
            <input
              type="text"
              value={props.motd}
              onChange={(e) => setProps({ ...props, motd: e.target.value })}
            />
          </div>

          <div className="field">
            <label>難易度</label>
            <select
              value={props.difficulty}
              onChange={(e) =>
                setProps({ ...props, difficulty: e.target.value })
              }
            >
              <option value="peaceful">ピースフル</option>
              <option value="easy">イージー</option>
              <option value="normal">ノーマル</option>
              <option value="hard">ハード</option>
            </select>
          </div>

          <div className="field">
            <label>ゲームモード</label>
            <select
              value={props.gamemode}
              onChange={(e) => setProps({ ...props, gamemode: e.target.value })}
            >
              <option value="survival">サバイバル</option>
              <option value="creative">クリエイティブ</option>
              <option value="adventure">アドベンチャー</option>
              <option value="spectator">スペクテイター</option>
            </select>
          </div>

          <div className="field">
            <label>最大人数</label>
            <input
              type="number"
              min={1}
              max={100}
              value={props.maxPlayers}
              onChange={(e) =>
                setProps({
                  ...props,
                  maxPlayers: Math.max(1, Number(e.target.value) || 1),
                })
              }
            />
          </div>

          <div className="field">
            <label>描画距離</label>
            <input
              type="number"
              min={3}
              max={32}
              value={props.viewDistance}
              onChange={(e) =>
                setProps({
                  ...props,
                  viewDistance: Math.min(
                    32,
                    Math.max(3, Number(e.target.value) || 10)
                  ),
                })
              }
            />
          </div>

          <div className="field full">
            <label>シード値</label>
            <input
              type="text"
              value={props.levelSeed}
              onChange={(e) =>
                setProps({ ...props, levelSeed: e.target.value })
              }
            />
          </div>

          <div className="field">
            <label className="toggle-row">
              <input
                type="checkbox"
                checked={props.pvp}
                onChange={(e) => setProps({ ...props, pvp: e.target.checked })}
              />
              <span>PvP</span>
            </label>
          </div>

          <div className="field">
            <label className="toggle-row">
              <input
                type="checkbox"
                checked={props.whiteList}
                onChange={(e) =>
                  setProps({ ...props, whiteList: e.target.checked })
                }
              />
              <span>ホワイトリスト</span>
            </label>
          </div>

          <div className="field full">
            <label className="toggle-row">
              <input
                type="checkbox"
                checked={props.onlineMode}
                onChange={(e) =>
                  setProps({ ...props, onlineMode: e.target.checked })
                }
              />
              <span>オンラインモード</span>
            </label>
          </div>
        </div>
      </div>

      <div style={{ display: "flex", justifyContent: "flex-end" }}>
        <button type="submit" className="btn btn-primary" disabled={saving}>
          <Save size={15} />
          {saving ? "保存中..." : "保存"}
        </button>
      </div>
    </form>
  );
}
