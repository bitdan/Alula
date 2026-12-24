import type { Strings } from '../i18n/strings';
import type { Card } from '../protocol/types';
import type { Notice } from './notifier';

const MAX_LENGTH = 400;

/** `summary` is all that shows on a locked screen that hides private content. */
export function textOf(notice: Notice, strings: Strings): { title: string; body: string; summary: string } {
  const summary = strings.notices[notice.kind](strings.agents[notice.agent] ?? notice.agent);
  const body = notice.card ? cardText(notice.card, strings) : summary;
  return { title: notice.title || summary, body: body.length > MAX_LENGTH ? `${body.slice(0, MAX_LENGTH)}…` : body, summary };
}

function cardText(card: Card, strings: Strings): string {
  const kind = strings.cards[card.kind];
  const detail = detailOf(card);
  return detail ? `${kind}: ${detail}` : kind;
}

function detailOf(card: Card): string {
  switch (card.kind) {
    case 'command':
      return card.command;
    case 'files':
      return card.files.map((file) => file.path).join('\n');
    case 'question':
      return card.questions.map((question) => question.question).join('\n');
    case 'tool':
      return card.name;
    case 'delegation':
      return card.title;
    // Such a command may hold secrets, and it needs a careful look in the app anyway.
    case 'setup':
    case 'permissions':
    case 'plan':
    case 'computer':
      return '';
  }
}
