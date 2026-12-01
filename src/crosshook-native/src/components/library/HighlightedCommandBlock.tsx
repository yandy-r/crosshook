import type { LaunchPreview } from '@/types/launch';
import { commandTokens, type TokenTone } from './commandPreviewTokens';

interface HighlightedCommandBlockProps {
  preview: LaunchPreview;
  profileName?: string;
  className?: string;
}

function tokenClass(tone: TokenTone): string {
  return `crosshook-hero-detail__command-token crosshook-hero-detail__command-token--${tone}`;
}

export function HighlightedCommandBlock({ preview, profileName, className }: HighlightedCommandBlockProps) {
  const classes = ['crosshook-hero-detail__highlighted-command', className].filter(Boolean).join(' ');
  const label = profileName ? `${profileName} launch command preview` : 'Launch command preview';
  const tokens = commandTokens(preview);

  return (
    <figure className="crosshook-hero-detail__command-figure" aria-label={label}>
      <pre className={classes}>
        <code>
          {tokens.map((token) => (
            <span key={token.key} className={tokenClass(token.tone)}>
              {token.text}
            </span>
          ))}
        </code>
      </pre>
    </figure>
  );
}

export default HighlightedCommandBlock;
