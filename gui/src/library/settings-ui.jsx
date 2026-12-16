/**
 * The shared shapes of the Settings page.
 *
 * Hand-written settings rows and grouped surfaces, used by every panel and by
 * the usage dashboard. They live here rather than in `SettingsPage.jsx` so a
 * panel in another file can render the same group without importing the page
 * that mounts it.
 */

import React from "react";

/**
 * One titled block in a settings panel.
 *
 * The reference groups related decisions into a quiet surface and divides the
 * rows inside it with a dotted rule. That reads as one subject with several
 * answers, rather than a page of unrelated cards. The heading is optional
 * because a few groups (the theme shelf) are already named by their control.
 */
export function SettingsGroup({
  title,
  note,
  action,
  titleId,
  groupRef,
  className = "",
  bodyClassName = "",
  children,
}) {
  return (
    <section className={`settings-group ${className}`.trim()} ref={groupRef}>
      {(title || note || action) && (
        <header className="settings-group-head">
          <div className="settings-group-copy">
            {title && <h3 id={titleId}>{title}</h3>}
            {note && <p>{note}</p>}
          </div>
          {action && <div className="settings-group-action">{action}</div>}
        </header>
      )}
      <div className={`settings-group-body ${bodyClassName}`.trim()}>{children}</div>
    </section>
  );
}

/**
 * A name and an explanation on the left, the decision on the right.
 *
 * `htmlFor` keeps the visible label bound to the control it names; a real
 * `<label>` is used whenever the control is labelable. Groups use `aria-
 * labelledby` in their own components, since a `label for` cannot name a
 * `role="radiogroup"` -- `labelId` passes that id through instead.
 */
export function SettingsRow({
  label,
  labelId,
  description,
  htmlFor,
  children,
  className = "",
  controlClassName = "",
}) {
  return (
    <div className={`settings-row ${className}`.trim()}>
      <div className="settings-row-copy">
        {htmlFor ? (
          <label className="settings-row-label" htmlFor={htmlFor} id={labelId}>
            {label}
          </label>
        ) : (
          <span className="settings-row-label" id={labelId}>
            {label}
          </span>
        )}
        {description && <small>{description}</small>}
      </div>
      <div className={`settings-row-control ${controlClassName}`.trim()}>
        {children}
      </div>
    </div>
  );
}
