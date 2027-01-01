# Accessibility

Goal: WCAG 2.2, levels A and AA. This is also the basis of [EN 301 549 V4.1.1](https://www.deque.com/blog/en-301-549-v4-1-1-is-final-what-changed-what-it-means-and-what-you-should-do/) and, through it, of the German BITV 2.0.

**State:** built and tested for this goal by the developers. There was **no test by people with disabilities and none by an independent body**. Public bodies need both for their own statement.

## What we do

| Need | Solution | WCAG |
|---|---|---|
| Keyboard only | Everything, including resizing the preview window | 2.1.1, 2.5.7 |
| Visible focus | Thick ring, never covered | 2.4.7, 2.4.11 |
| Screen reader | Landmarks, headings, lists; new messages are announced; errors are linked to their field | 1.3.1, 4.1.3 |
| Writing | The buttons for formats are one stop for the Tab key, arrows lead through them; emojis have names and can be searched; headings in messages leave no gaps | 2.1.1, 1.3.1 |
| Low vision | Contrast at least 4.5 : 1, also with the colour of an organisation, which Relay adjusts, usable at 400 percent, own zoom allowed, light and dark | 1.4.3, 1.4.10, 1.4.12 |
| Colour blindness | Levels have a sign and a word, not only a colour; new messages have a line and a word | 1.4.1 |
| Keeping the overview | Settings in areas with one name in the list and as heading; what belongs together is in one frame; icons always have a name; on phones the keyboard goes on at the heading of the chosen area | 2.4.6, 2.4.3 |
| Reading difficulties | Short words, [Atkinson Hyperlegible Next](https://www.brailleinstitute.org/freefont/) | 3.1.5 (AAA) |
| Motor difficulties | Targets of at least 24, usually 44 pixels; no dragging needed | 2.5.8 |
| Sensitivity to motion | Follows the setting of the device | 2.3.3 (AAA) |
| Signing in | Passwords can be pasted, shown and remembered; passkeys, no puzzles | 3.3.8 |
| Pictures from others | The app asks for a description and says if there is none | 1.1.1 |
| PDF | The text of each page is available to screen readers | 1.1.1 |
| Languages | Nine, each marked in the code for screen readers, also in the list to choose from | 3.1.1, 3.1.2 |

## How we test

* [axe](https://github.com/dequelabs/axe-core) checks each screen in light and dark, in both clients and in the Windows app, with every change. Such tools find only a part of all problems.
* A test goes through signing in, writing and settings with the keyboard alone.
* A test checks that new messages are announced.
* A test checks a narrow screen without scrolling sideways, in all languages, and that nothing is under the clock of a phone.

## Known gaps

* Videos: Relay shows subtitles only if they are part of the file; there is no field for a transcript apart from the description.
* PDF: headings, tables and descriptions of pictures in the file are lost, only plain text remains. Save the file for full access.
* Scanned PDF pages have no text; the app says so.
* Real-time text, clause 6 of EN 301 549, does not apply because Relay has no calls. With calls it would become a duty.
* Danish, Dutch, French, Italian, Polish, Portuguese and Spanish were translated by machine. People who speak them have not read them yet.
* Not tested yet with NVDA, JAWS, VoiceOver or TalkBack by hand.

## Your own statement

Public bodies in the EU must publish a statement with a way to give feedback. Use this page as a source, add your contact, the arbitration board and the date of your own test.
