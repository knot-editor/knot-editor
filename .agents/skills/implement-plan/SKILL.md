---
name: implement-plan
description: Implement the next unfinished checkpoint of a named Knot execution plan, or the one explicitly requested, then stop at its review gate. Use for executing a plan checkpoint, not drafting a plan.
---

# Implement the next checkpoint

- Read the requested plan and repository instructions. If the user names a checkpoint, implement that checkpoint; otherwise select the next unfinished checkpoint. Check its prerequisites and follow the plan's scope, review gate, and delivery protocol. Do not start a later checkpoint in the same request.
- Check the working tree before editing. Preserve unrelated user changes. Resolve open implementation choices from the plan, code, and repository guidance; raise only decisions that genuinely need the user's input.
- Complete the selected checkpoint, including relevant automated tests and documentation. Keep the plan current as work lands, marking completed items with ✅ and recording material scope decisions. Do not mark an item complete until its acceptance criteria are met.
- Whenever the checkpoint adds or changes architecture references, decisions, the roadmap, settings, or guides (typically the last checkpoint), read `.agents/skills/review-docs/SKILL.md` before writing them and write to its checks from the start: each fact in its single home, current state only (no history or plan progress), decision entries that meet the entry rules with a matching index line, and no prose longer than what it says. The aim is that a later documentation review has nothing to fix. This is a reading, not running the review itself.
- Follow `docs/README.md` for documentation ownership. After checkpoint approval, reduce its execution details to a short completion note with current documentation links. Preserve consequential evidence and validation limitations, not accumulating test-count histories or implementation inventories. Retain unfinished requirements and pending review gates.
- **IMPORTANT**: Commit each verified logical step as soon as it is done, splitting into as many commits as the work needs — never accumulate steps to commit at the end. Respect local commit and formatting rules. If the request authorizes subagents, use them where independent work benefits from delegation. Don't mark the checkpoint ✅ or write its completion note before approval. Put 🚧 on its heading in the commit with the work, which means "ready for review"; the user's approval commit replaces it with ✅ and the completion note.
- Before stopping at a gate that involves manual review in the real app, run `cargo build -p knot-app` (after the final commit, so the build matches the committed tree) so the user can launch the app immediately without waiting for compilation. Fix any build failure before reporting.
- Stop at the selected checkpoint's review or manual gate with the tree clean: report what is ready for review and what, if anything, remains for the user to verify. An approving reply on its own closes that checkpoint: mark it complete per the completion-note rule above, commit that documentation change, leave the tree clean, and end the turn. Starting the next checkpoint takes an explicit request to continue.

## Completing a whole plan

When the selected checkpoint is the **last** one and every completion criterion and required gate has passed, finish implementation, tests, documentation, and their commits first. Then preserve durable behavior in the architecture docs and rationale in the `docs/decisions/` topic files and their `docs/decisions.md` index, following the entry rules in `docs/README.md`, and remove the completed plan from `docs/plans/` in a **separate final commit**. Update references to the removed plan in that commit; Git retains its execution history. Do not remove a plan while another checkpoint or gate remains open.

The plan's release note (see the plan's "Release notes" section) must reach the nightly notes. Put it as `Release-note:` trailers on the commit that makes the behavior usable, and at the latest on the final plan-removal commit; revise the drafted wording to what actually shipped. A plan with no user-visible effect has none.
