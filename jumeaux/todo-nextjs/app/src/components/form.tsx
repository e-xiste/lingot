import type { ReactNode } from 'react'
import { PRIORITIES, type Priority } from '@/lib/validation'

type FormProps = { action: string; csrf: string; run: string; className?: string; label?: string; children: ReactNode }

/** Formulaire protégé. Un formulaire de saisie (`className`) porte `noValidate` :
 *  les refus viennent du serveur, avec leur message. */
export function Form({ action, csrf, run, className, label, children }: FormProps) {
  return (
    <form method="post" action={action} className={className} aria-label={label} noValidate={className !== undefined}>
      <input type="hidden" name="csrf" value={csrf} />
      <input type="hidden" name="do" value={run} />
      {children}
    </form>
  )
}

export function FormError({ message }: { message?: string | null }) {
  return message ? <p className="error" role="alert" data-testid="form-error">{message}</p> : null
}

export function PrioritySelect({ testId, value }: { testId: string; value: Priority }) {
  return (
    <select name="priority" defaultValue={value} data-testid={testId}>
      {PRIORITIES.map((priority) => <option key={priority} value={priority}>{priority}</option>)}
    </select>
  )
}
