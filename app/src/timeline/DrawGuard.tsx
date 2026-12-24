import { Component, type ReactNode } from "react";

interface DrawGuardProps {
  /** What the children draw: another one is tried again. */
  drawn: unknown;
  fallback: ReactNode;
  children: ReactNode;
}

/** Shows `fallback` once drawing `children` fails; without it React takes the whole window away. */
export class DrawGuard extends Component<DrawGuardProps> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  // React keeps a caught error from the window's own listener, which logs it.
  override componentDidCatch(error: unknown) {
    reportError(error);
  }

  override componentDidUpdate(before: DrawGuardProps) {
    if (this.state.failed && before.drawn !== this.props.drawn) this.setState({ failed: false });
  }

  override render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}
