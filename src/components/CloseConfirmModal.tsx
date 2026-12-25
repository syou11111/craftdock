import { AlertTriangle } from "lucide-react";

interface CloseConfirmModalProps {
  stopping: boolean;
  error: string | null;
  onStopAndExit: () => void;
  onForceExit: () => void;
  onCancel: () => void;
}

export function CloseConfirmModal({
  stopping,
  error,
  onStopAndExit,
  onForceExit,
  onCancel,
}: CloseConfirmModalProps) {
  return (
    <div className="modal-backdrop">
      <div className="modal" style={{ maxWidth: 440 }}>
        <div className="modal-header">
          <h2 style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <AlertTriangle size={18} color="#f0b429" />
            サーバー稼働中
          </h2>
        </div>

        <div className="modal-body">
          <div style={{ color: "var(--text-secondary)", fontSize: 13.5 }}>
            停止してから終了しますか？
          </div>
          {error && <div className="banner banner-error">{error}</div>}
          {stopping && (
            <div className="banner banner-info">停止中...</div>
          )}
        </div>

        <div className="modal-footer">
          <button
            type="button"
            className="btn btn-danger btn-sm"
            disabled={stopping}
            onClick={onForceExit}
          >
            強制終了
          </button>

          <div className="modal-footer-right">
            <button
              type="button"
              className="btn"
              disabled={stopping}
              onClick={onCancel}
            >
              キャンセル
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={stopping}
              onClick={onStopAndExit}
            >
              {stopping ? "停止中..." : "停止して終了"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
