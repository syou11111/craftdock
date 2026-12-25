import { Archive, RotateCcw, Trash2 } from "lucide-react";
import type { BackupItem } from "../types";

interface BackupTabProps {
  backups: BackupItem[];
  isThisRunning: boolean;
  busy: boolean;
  onCreateBackup: () => Promise<void>;
  onRestoreBackup: (filename: string) => Promise<void>;
  onDeleteBackup: (filename: string) => Promise<void>;
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString("ja-JP");
}

export function BackupTab({
  backups,
  isThisRunning,
  busy,
  onCreateBackup,
  onRestoreBackup,
  onDeleteBackup,
}: BackupTabProps) {
  return (
    <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 12,
          flexWrap: "wrap",
        }}
      >
        <h3 className="form-section-title" style={{ marginBottom: 0 }}>
          バックアップ
        </h3>
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy || isThisRunning}
          onClick={onCreateBackup}
        >
          <Archive size={15} />
          今すぐ作成
        </button>
      </div>

      {backups.length === 0 ? (
        <div
          style={{
            padding: "20px 12px",
            textAlign: "center",
            color: "var(--text-muted)",
            fontSize: 13,
          }}
        >
          バックアップなし
        </div>
      ) : (
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ファイル名</th>
                <th>作成日時</th>
                <th>サイズ</th>
                <th style={{ textAlign: "right" }}>操作</th>
              </tr>
            </thead>
            <tbody>
              {backups.map((b) => (
                <tr key={b.filename}>
                  <td style={{ fontFamily: "var(--font-mono)", fontSize: 12.5 }}>
                    {b.filename}
                  </td>
                  <td>{formatDate(b.createdAt)}</td>
                  <td>{formatSize(b.sizeBytes)}</td>
                  <td>
                    <div className="table-actions">
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={busy || isThisRunning}
                        onClick={() => onRestoreBackup(b.filename)}
                      >
                        <RotateCcw size={13} />
                        復元
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm btn-danger"
                        disabled={busy}
                        onClick={() => onDeleteBackup(b.filename)}
                      >
                        <Trash2 size={13} />
                        削除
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
