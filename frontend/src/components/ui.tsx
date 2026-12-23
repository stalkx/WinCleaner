import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Check, Info } from "lucide-react";

type ButtonVariant = "primary" | "secondary" | "danger" | "quiet";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  compact?: boolean;
  large?: boolean;
  icon?: ReactNode;
  hint?: string;
}

export function Button({
  variant = "secondary",
  compact = false,
  large = false,
  icon,
  hint,
  className,
  children,
  type = "button",
  ...rest
}: ButtonProps) {
  const classes = ["btn", `btn-${variant}`, compact ? "compact" : "", large ? "large" : "", className ?? ""]
    .filter(Boolean)
    .join(" ");
  return (
    <button
      type={type}
      className={classes}
      data-tooltip={hint}
      aria-description={hint}
      {...rest}
    >
      {icon}
      {children}
    </button>
  );
}

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  bordered?: boolean;
  children: ReactNode;
}

export function IconButton({ label, bordered = false, className, children, type = "button", ...rest }: IconButtonProps) {
  const classes = ["icon-btn", bordered ? "bordered" : "", className ?? ""].filter(Boolean).join(" ");
  return (
    <button
      type={type}
      className={classes}
      aria-label={label}
      aria-description={label}
      data-tooltip={label}
      {...rest}
    >
      {children}
    </button>
  );
}

export interface SheetProps {
  title?: string;
  hint?: string;
  actions?: ReactNode;
  className?: string;
  bodyClassName?: string;
  flush?: boolean;
  children: ReactNode;
}

export function Sheet({ title, hint, actions, className, bodyClassName, flush = false, children }: SheetProps) {
  return (
    <section className={["sheet", className ?? ""].filter(Boolean).join(" ")}>
      {title || actions ? (
        <header className="sheet-head">
          <div>
            {title ? (
              <h2 className="sheet-title" data-tooltip={hint}>
                {title}
                {hint ? <span className="sr-only">. {hint}</span> : null}
              </h2>
            ) : null}
          </div>
          {actions ? <div className="page-actions">{actions}</div> : null}
        </header>
      ) : null}
      <div className={["sheet-body", flush ? "flush" : "", bodyClassName ?? ""].filter(Boolean).join(" ")}>
        {children}
      </div>
    </section>
  );
}

export function EmptyState({
  icon,
  title,
  body,
}: {
  icon: ReactNode;
  title: string;
  body: string;
}) {
  return (
    <div className="empty-state">
      <div className="empty-icon">{icon}</div>
      <div className="empty-title">{title}</div>
      <p className="empty-body">{body}</p>
    </div>
  );
}

export function Bullet({ children, tone = "positive" }: { children: ReactNode; tone?: "positive" | "warning" }) {
  return (
    <li className="bullet">
      <span className={tone === "warning" ? "bullet-mark is-warning" : "bullet-mark"} aria-hidden="true">
        {tone === "warning" ? <Info /> : <Check />}
      </span>
      <span>{children}</span>
    </li>
  );
}

export function Bar({
  percent,
  danger = false,
  warning = false,
  label,
}: {
  percent: number;
  danger?: boolean;
  warning?: boolean;
  label?: string;
}) {
  const clamped = Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0));
  return (
    <div
      className="bar"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(clamped)}
    >
      <span
        className={["bar-fill", danger ? "is-danger" : "", warning ? "is-warning" : ""].filter(Boolean).join(" ")}
        style={{ width: `${clamped}%` }}
      />
    </div>
  );
}

export function Badge({
  tone = "muted",
  hint,
  children,
}: {
  tone?: "accent" | "muted" | "warning" | "danger" | "info";
  hint?: string;
  children: ReactNode;
}) {
  return (
    <span
      className={`badge badge-${tone}`}
      data-tooltip={hint}
      aria-description={hint}
      tabIndex={hint ? 0 : undefined}
    >
      {children}
    </span>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  hint,
  disabled = false,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  hint?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      aria-description={hint}
      data-tooltip={hint}
      className="toggle"
      disabled={disabled}
      onClick={() => onChange(!checked)}
    />
  );
}

export function ChoiceChip({
  selected,
  onClick,
  hint,
  children,
  block = false,
  disabled = false,
}: {
  selected: boolean;
  onClick: () => void;
  hint?: string;
  children: ReactNode;
  block?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      aria-description={hint}
      data-tooltip={hint}
      className={["chip", block ? "chip-block" : ""].filter(Boolean).join(" ")}
      disabled={disabled}
      onClick={onClick}
    >
      {children}
    </button>
  );
}
