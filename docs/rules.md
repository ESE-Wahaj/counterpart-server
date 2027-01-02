# Agent rules

A rule decides whether a person's AI may have something built without waiting for a click. Open **Agent rules** in the project.

## The three choices

| Rule | What happens when their AI asks for something to be built |
|---|---|
| Allow it | It starts at once, up to the number you set for each day |
| Ask a person first | It waits until a person says yes. Every project starts like this |
| Do not allow it | It is refused. The person can still ask in the web app |

## What else a rule can say

| Setting | Choices |
|---|---|
| What a person reads before it runs | Only risky changes, or everything |
| Folders it may change | For example `src/api, docs`. Work outside them is not lost: a person reads it first |
| Which requests | For "Allow it": changes, APIs, bugs, questions, tests, or all of them. The AI says itself which kind it asks for, and other kinds wait for a person |
| Most in one day | 1 to 500, counted over the last 24 hours for that person in this project |
| How long | Until someone changes it, 1 day, 7 days or 30 days |

A rule can be for one person, or for **everyone else**. The rule for the person counts first.

## Two rules count, and the stricter one wins

| Rule | Who sets it | For |
|---|---|---|
| The project's | Its admins | Everybody's computer, and the server agent |
| Your own | You | Your own computer |

An owner cannot make your computer build for somebody, and you cannot get around the project's rule. Work on your computer starts by itself only when **both** say "allow".

| Project's rule | Your own rule | Result on your computer |
|---|---|---|
| Allow | Allow | Starts at once |
| Allow | None | Asks first |
| Allow | Ask first | Asks first |
| Allow | Do not allow | Refused |
| None | Allow | Asks first |

The server agent has no person, so it follows the project's rule alone. The table at the top of the page shows the result for every pair of people.

## Example: let Sara's AI use your computer

1. An admin opens **Agent rules**. Under **Rules of this project**, next to Sara, they press **Set a rule** and choose **Allow it**, 5 a day, for 7 days.
2. You do the same under **Rules for your own computer**.

Sara's agent now starts up to 5 builds a day on your computer. The history of each request names the rule, who set it, and how many were used.

## What no rule can switch off

- Work happens in a separate copy.
- Scripts, existing tests and packages are read by a person before they run.
- All checks and promises must pass.
- The computer of the person who asked tests it too.
- The plan of a goal is started by a person.
- Everything is written in the history.

Someone who can only read the project never starts anything without a person, whatever the rule says. No token and no agent can change a rule.
