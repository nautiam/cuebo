import { Component, type ReactNode } from "react";

/** Shows `fallback` once drawing `children` fails; without it React takes the whole window away. */
export class DrawGuard extends Component<{ fallback: ReactNode; children: ReactNode }> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  // React keeps a caught error from the window's own listener, which logs it.
  override componentDidCatch(error: unknown) {
    reportError(error);
  }

  override render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}
