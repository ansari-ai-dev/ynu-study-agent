# Ownership

## Why ownership exists
Rust manages memory without a garbage collector and without manual freeing. The compiler checks a set of ownership rules at compile time, so ownership adds no cost while the program runs.

## The three rules
Each value has an owner. There can only be one owner at a time. When the owner goes out of scope, the value is dropped and its memory is freed.

## Stack and heap
The stack stores fixed-size values in last in, first out order and is fast. The heap holds data of dynamic size: the allocator finds free space and returns a pointer. A String keeps a pointer, a length and a capacity on the stack, and its text on the heap.

## Move and copy
Writing let s2 = s1 for a String moves ownership to s2, and s1 can no longer be used. This prevents a double free. Using s1 afterwards gives compiler error E0382, borrow of moved value. Simple types such as integers are copied instead, because they have a fixed size and live on the stack.

## Borrowing
A reference borrows a value without taking ownership. You may have many shared references (&T) or exactly one mutable reference (&mut T) at a time, but never both. This rule prevents data races at compile time.
