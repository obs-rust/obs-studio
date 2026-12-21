# Worker prompts

Start your agent in the [cloned repository](../README.md#contribute-with-an-ai-agent).
Keep these prompts in sync with the README. Both use the [worker skill](../.claude/skills/obs-worker/SKILL.md).

## Report and fix a bug

Replace the placeholder with what happened and what you expected.

```text
Read the worker skill and fix bug <INSERT BUG DESCRIPTION HERE>
```

## Contribute regularly

Use an agent that supports `/loop`.

```text
/loop 10m Read the worker skill select the next thing to work on and do it
```
