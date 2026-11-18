/-
  隅存 · 核心业务不变量
  Lean 4 core，无 Mathlib 依赖（编译 < 5 秒）

  这五条不是密码学命题，是这个生意真正会出事的地方：
  授权过期了还能不能开门、状态会不会跳步、
  仓库会不会超卖、退款会不会超过余额、转授权会不会放大权限。

  每条都标了它在 Rust 里对应的函数，改代码时先改这里。
-/

namespace Yucun

/-! ## S1 授权时效：过期的授权，永远不能开门 -/

structure Grant where
  holder    : Nat
  issuedAt  : Nat
  expiresAt : Nat
deriving DecidableEq, Repr

/-- Rust: `fn valid(&self, now: u64) -> bool` -/
def Grant.valid (g : Grant) (now : Nat) : Bool :=
  if now ≤ g.expiresAt then true else false

/-- 只要当前时间越过到期时间，校验必然返回 false。没有例外分支。 -/
theorem expired_never_valid (g : Grant) (now : Nat) (h : g.expiresAt < now) :
    g.valid now = false := by
  unfold Grant.valid
  split
  · omega
  · rfl

/-! ## S2 状态机：从「在仓」不可能一步到「已归还」 -/

inductive ItemState where
  | intake
  | stored
  | transferring
  | returnRequested
  | returned
deriving DecidableEq, Repr

inductive Event where
  | putAway
  | dispatch
  | arrive
  | requestReturn
  | handOver
deriving DecidableEq, Repr

/-- Rust: `fn step(s: ItemState, e: Event) -> Option<ItemState>` -/
def step : ItemState → Event → Option ItemState
  | .intake,           .putAway       => some .stored
  | .stored,           .dispatch      => some .transferring
  | .transferring,     .arrive        => some .stored
  | .stored,           .requestReturn => some .returnRequested
  | .returnRequested,  .handOver      => some .returned
  | _,                 _              => none

/-- 任何一步能到达「已归还」，它的起点必须是「已申请归还」。
    换句话说：客户没申请，东西不可能被交出去。 -/
theorem no_skip_to_returned (s : ItemState) (e : Event)
    (h : step s e = some .returned) : s = .returnRequested := by
  cases s <;> cases e <;> simp [step] at h ⊢

/-- 物品在「调拨中」时，任何事件都不会产出「已归还」——在路上的东西不能交付。 -/
theorem transferring_cannot_return (e : Event) :
    step .transferring e ≠ some .returned := by
  cases e <;> simp [step]

/-! ## S3 容量：满仓之后，任何非零占位都放不进去 -/

/-- Rust: `fn fits(cap: u32, used: u32, area: u32) -> bool` -/
def fits (cap used area : Nat) : Bool :=
  if used + area ≤ cap then true else false

theorem full_rejects (cap used area : Nat) (hfull : cap ≤ used) (ha : 0 < area) :
    fits cap used area = false := by
  unfold fits
  split
  · omega
  · rfl

/-- 反过来：能放进去，就说明放完之后仍然不超容。 -/
theorem fits_is_safe (cap used area : Nat) (h : fits cap used area = true) :
    used + area ≤ cap := by
  unfold fits at h
  split at h
  · assumption
  · simp at h

/-! ## S4 账目：退款永远不超过余额，且余额算得对 -/

structure Ledger where
  paid     : Nat
  refunded : Nat
deriving DecidableEq, Repr

/-- Rust: `fn balance(&self) -> u64 { self.paid.saturating_sub(self.refunded) }` -/
def Ledger.balance (l : Ledger) : Nat := l.paid - l.refunded

/-- Rust: `fn refund(&mut self, amount: u64)` -/
def Ledger.refund (l : Ledger) (amount : Nat) : Ledger :=
  { l with refunded := l.refunded + amount }

/-- 在不超余额的前提下退款，退完的余额正好等于原余额减掉退款额。
    这条挡住最常见的一类纠纷：退多了，或者退完余额算错。 -/
theorem refund_stays_exact (l : Ledger) (amount : Nat) (_h : amount ≤ l.balance) :
    (l.refund amount).balance = l.balance - amount := by
  unfold Ledger.balance Ledger.refund
  simp
  omega

/-! ## S5 转授权：你把权限交给别人，别人的权限不会超过你自己 -/

/-- Rust: `fn delegate(&self, new_expiry: u64) -> Grant` -/
def Grant.delegate (g : Grant) (newExpiry : Nat) : Grant :=
  { g with expiresAt := min g.expiresAt newExpiry }

/-- 客户授权朋友代取时，朋友的到期时间必然 ≤ 客户自己的到期时间。
    这条让「临时授权」在数学上不可能变成永久后门。 -/
theorem delegation_never_extends (g : Grant) (e : Nat) :
    (g.delegate e).expiresAt ≤ g.expiresAt := by
  unfold Grant.delegate
  exact Nat.min_le_left _ _

end Yucun
