import { useEffect, useMemo, useRef, useState } from "react";
import { Send } from "lucide-react";
import type { RuntimeStats, ServerLogEvent, ServerStatus } from "../types";

interface ConsoleTabProps {
  isThisRunning: boolean;
  status: ServerStatus;
  stats: RuntimeStats;
  allocatedMemoryMb: number;
  logs: ServerLogEvent[];
  onSendCommand: (command: string) => Promise<void>;
}

const STATUS_LABEL: Record<ServerStatus, string> = {
  stopped: "停止中",
  starting: "起動中",
  running: "稼働中",
  stopping: "停止処理中",
};

function formatUptime(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return `${m}:${String(s).padStart(2, "0")}`;
}

const QUICK_COMMANDS = [
  { label: "list", cmd: "list" },
  { label: "save-all", cmd: "save-all" },
  { label: "time set day", cmd: "time set day" },
  { label: "weather clear", cmd: "weather clear" },
];

export function ConsoleTab({
  isThisRunning,
  status,
  stats,
  allocatedMemoryMb,
  logs,
  onSendCommand,
}: ConsoleTabProps) {
  const [command, setCommand] = useState("");
  const [filterText, setFilterText] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const viewportRef = useRef<HTMLDivElement | null>(null);

  const filteredLogs = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    if (!q) return logs;
    return logs.filter(
      (l) =>
        l.line.toLowerCase().includes(q) || l.level.toLowerCase().includes(q)
    );
  }, [logs, filterText]);

  useEffect(() => {
    if (autoScroll && viewportRef.current) {
      viewportRef.current.scrollTop = viewportRef.current.scrollHeight;
    }
  }, [filteredLogs, autoScroll]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = command.trim();
    if (!trimmed || !isThisRunning) return;
    setCommand("");
    await onSendCommand(trimmed);
  };

  return (
    <div className="console-wrapper">
      <div className="stats-grid">
        <div className="stat-card">
          <div className="stat-label">状態</div>
          <div className="stat-value">
            {isThisRunning ? STATUS_LABEL[status] : "停止中"}
          </div>
          <div className="stat-sub">
            {isThisRunning ? formatUptime(stats.uptimeSecs) : "-"}
          </div>
        </div>

        <div className="stat-card">
          <div className="stat-label">CPU</div>
          <div className="stat-value">
            {isThisRunning ? `${stats.cpuPercent.toFixed(1)}%` : "-"}
          </div>
        </div>

        <div className="stat-card">
          <div className="stat-label">メモリ</div>
          <div className="stat-value">
            {isThisRunning ? `${stats.memoryMb} MB` : "-"}
          </div>
          <div className="stat-sub">/ {allocatedMemoryMb} MB</div>
        </div>

        <div className="stat-card">
          <div className="stat-label">プレイヤー</div>
          <div className="stat-value">
            {isThisRunning ? `${stats.players.length}` : "-"}
          </div>
          <div
            className="stat-sub"
            title={isThisRunning ? stats.players.join(", ") : ""}
          >
            {isThisRunning && stats.players.length > 0
              ? stats.players.join(", ")
              : "-"}
          </div>
        </div>
      </div>

      <div className="console-card">
        <div className="console-toolbar">
          <input
            type="text"
            className="console-search"
            placeholder="ログ検索"
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
          />
          <label
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: 6,
              fontSize: 12,
              color: "var(--text-secondary)",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(e) => setAutoScroll(e.target.checked)}
              style={{ accentColor: "var(--accent)" }}
            />
            自動スクロール
          </label>
        </div>

        <div className="log-viewport" ref={viewportRef}>
          {filteredLogs.length === 0 ? (
            <div style={{ color: "var(--text-muted)" }}>ログなし</div>
          ) : (
            filteredLogs.map((entry, idx) => (
              <div key={`${entry.timestamp}-${idx}`} className="log-line">
                <span className="log-time">[{entry.timestamp}]</span>
                <span className={`log-${entry.level}`}>{entry.line}</span>
              </div>
            ))
          )}
        </div>

        <form className="console-input-bar" onSubmit={handleSubmit}>
          <input
            type="text"
            placeholder="コマンド入力"
            disabled={!isThisRunning || status === "stopped"}
            value={command}
            onChange={(e) => setCommand(e.target.value)}
          />
          <button
            type="submit"
            className="btn btn-primary"
            disabled={!isThisRunning || status === "stopped" || !command.trim()}
          >
            <Send size={14} />
            送信
          </button>
        </form>

        <div className="quick-commands">
          {QUICK_COMMANDS.map((q) => (
            <button
              key={q.cmd}
              type="button"
              className="btn btn-sm"
              disabled={!isThisRunning || status === "stopped"}
              onClick={() => onSendCommand(q.cmd)}
            >
              {q.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
