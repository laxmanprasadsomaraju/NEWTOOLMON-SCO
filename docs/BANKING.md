# Bank, payments and tax

Keystead reads what your bank gives you and prepares what your bank asks for. It never connects to a bank, and nothing is paid from here.

## Statements
1. Under **Bank**, add your account.
2. Download the statement from your bank and drop it on the page. CSV files of any shape, camt.053, MT940 and OFX work. For a CSV, Keystead finds the columns itself and asks when the file can't settle something, such as whether 03/04 is in March or April.
3. You see what is in the file before anything is taken in. A line that is here already is left out, also when two files overlap. A line with the same day and amount but other words is marked, and you decide.

Each line then gets a proposal:

| Proposal | What it means |
|---|---|
| Certain | Number and amount agree, and nothing else fits as well. *Confirm all certain* books them together. |
| Likely | Several things agree. One click after a look. |
| Maybe | Something points to it. You choose. |
| Saved text | Somebody saved what this text means. |

A line can pay several invoices, or part of one. If a fee was kept back, tick *Book the difference as an expense*. Payments go through the same code as payments entered by hand, so balances and statuses follow. If you entered a payment by hand earlier, the line is tied to it and not booked twice. *Undo* takes back what confirming made.

A text is only remembered when you tick the box.

## Paying suppliers and staff
Choose approved bills and expenses under **Bank, To pay**. Then somebody else approves the run, and after that you can take the file: SEPA (pain.001) for euros, or a CSV. Upload it at your bank and release it there. When the next statement shows the payments, they are matched; you can also mark them as paid by hand.

An admin can switch off the second person under **Bank, Accounts**. That is meant for organisations with one person in charge.

**Bank details** are encrypted, shown by their last digits, and only open to people who may change finance, and to each colleague for their own account. Showing a full number and changing one are both logged. When an account number changed since the last payment, or is used for the first time, the run says so. Call the supplier on a number you already had: a mail with "our new account" is a common fraud. If details change after a run was prepared, it can't be approved until it has been prepared again.

IBANs are checked by their check digits. That finds typing errors. It doesn't tell whose account it is.

## Statement of account
Every client has one under **Companies, Statement**: invoices, credit notes and payments of a period with the balance after each, as PDF, Excel or email. Clients who may see invoices find it in the portal.

## Tax overview
Tax collected and paid by rate, with the documents behind each figure, by date of invoice or of payment. It is a list to hand to your accountant. Keystead doesn't check it against any law and doesn't file anything.

- A receipt says how much tax is in it but not at which rate. The rate is worked out and shown only when it is one of yours; otherwise it says *Several or unknown*.
- Expenses count on the day of the receipt, also by date of payment.

## Mileage and daily allowances
An admin enters the rates under **Expenses, Mileage and daily rates**, per country and from which day they count. Keystead brings no figures. After that, a new expense offers *Drive* and *Daily allowance*: enter the distance or the days, and the project if the client pays.

## What agents may do
Read lines and proposals, take statements in, and prepare payment runs. Booking money asks for your yes. Approving a run, taking the file, seeing bank details, changing accounts and saving texts are for people only.

## Not here
Direct bank connections, sending payments, foreign payments outside SEPA other than by CSV, and tax filing.
