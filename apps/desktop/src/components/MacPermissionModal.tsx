import { useEffect } from "react";

export type MacPermModalMode = "guide" | "restart" | "retry" | "done";
export type MacPermKind = "screen" | "accessibility";

export type MacPermModalProps = {
  tr: (zh: string, en: string) => string;
  open: boolean;
  mode: MacPermModalMode;
  screenGranted: boolean;
  accessibilityGranted: boolean;
  openedScreen: boolean;
  openedAccessibility: boolean;
  onOpenSystemPermission: (kind: MacPermKind) => void;
  onRestartApp: () => void;
  onClose: () => void;
};

/**
 * Centered macOS permission prompt, restart action, and completion confirmation.
 * Follows docs/DESIGN.md: single surface, neutral typography, semantic status dots,
 * and one clear primary action.
 */
export function MacPermissionModal({
  tr,
  open,
  mode,
  screenGranted,
  accessibilityGranted,
  openedScreen,
  openedAccessibility,
  onOpenSystemPermission,
  onRestartApp,
  onClose,
}: MacPermModalProps) {
  const allGranted = screenGranted && accessibilityGranted;
  const effectiveMode: MacPermModalMode = allGranted ? "done" : mode;
  const readyToRestart =
    !allGranted &&
    (effectiveMode === "restart" ||
      effectiveMode === "retry" ||
      ((screenGranted || openedScreen) && (accessibilityGranted || openedAccessibility)));

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const title =
    effectiveMode === "done"
      ? tr("权限设置已完成", "Permissions Ready")
      : effectiveMode === "retry"
      ? tr("仍需开启系统权限", "Permissions Still Needed")
      : readyToRestart
      ? tr("重启 FastDesk 使权限生效", "Restart FastDesk to Apply")
      : tr("开启 macOS 权限", "Allow macOS Permissions");

  const desc =
    effectiveMode === "done"
      ? tr(
          "两项系统权限均已生效，现在可以从其他设备连接本机。",
          "Both permissions are active. Other devices can now connect to this Mac."
        )
      : effectiveMode === "retry"
      ? tr(
          "若已勾选仍未生效，请在系统设置中先移除 FastDesk 再重新添加，然后重启。",
          "If already enabled, remove FastDesk from the list in System Settings, add it again, then restart."
        )
      : readyToRestart
      ? tr(
          "屏幕录制权限需重启 FastDesk 后生效，无需重启电脑。",
          "Restart FastDesk for Screen Recording to take effect. No Mac reboot needed."
        )
      : tr(
          "在系统设置中勾选以下权限，完成后直接在此重启 FastDesk。",
          "Allow both items in System Settings, then restart FastDesk here."
        );

  return (
    <div className="fd-modal-mask fd-perm-mask" onClick={onClose}>
      <div
        className="fd-modal fd-perm-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="fd-perm-modal-title"
        onClick={(e) => e.stopPropagation()}
      >
        <strong id="fd-perm-modal-title">{title}</strong>
        <p className="fd-perm-modal-desc">{desc}</p>

        <div className="fd-settings-card fd-perm-modal-list">
          <div className="fd-settings-item">
            <span>{tr("屏幕录制", "Screen Recording")}</span>
            {screenGranted ? (
              <span className="fd-perm-ok">{tr("已完成", "Done")}</span>
            ) : openedScreen && effectiveMode !== "retry" ? (
              <button
                type="button"
                className="fd-perm-wait"
                title={tr("重新打开系统设置", "Reopen System Settings")}
                onClick={() => onOpenSystemPermission("screen")}
              >
                {tr("待重启", "Pending restart")}
              </button>
            ) : (
              <button
                type="button"
                className="fd-btn-sm"
                onClick={() => onOpenSystemPermission("screen")}
              >
                {tr("前往开启", "Enable")}
              </button>
            )}
          </div>

          <div className="fd-settings-item">
            <span>{tr("辅助功能", "Accessibility")}</span>
            {accessibilityGranted ? (
              <span className="fd-perm-ok">{tr("已完成", "Done")}</span>
            ) : (
              <button
                type="button"
                className="fd-btn-sm"
                onClick={() => onOpenSystemPermission("accessibility")}
              >
                {openedAccessibility && effectiveMode !== "retry"
                  ? tr("重新打开", "Reopen")
                  : tr("前往开启", "Enable")}
              </button>
            )}
          </div>
        </div>

        <div className="fd-perm-modal-actions">
          {effectiveMode === "done" ? (
            <>
              <span />
              <button
                type="button"
                className="fd-btn-primary"
                onClick={onClose}
              >
                {tr("完成", "Done")}
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                className="fd-btn-sm"
                onClick={onClose}
              >
                {tr("稍后", "Later")}
              </button>
              <span />
              <button
                type="button"
                className="fd-btn-primary"
                onClick={onRestartApp}
              >
                {tr("重启 FastDesk", "Restart FastDesk")}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
