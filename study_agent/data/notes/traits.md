# Generics and Traits

## Generics
A generic type parameter such as T lets one function work for many types, for example fn largest<T>(list: &[T]) -> T. It avoids writing the same function once per type. Result<T, E> and Option<T> are generic enums from the standard library.

## Trait bounds
A generic function cannot use an operation unless the type is known to support it. Comparing two values of type T with > fails to compile. The fix is a trait bound such as T: PartialOrd, which means T must support comparison.

## Traits
A trait describes shared behaviour as a set of method signatures. A type provides the behaviour with impl Trait for Type. A trait can also supply default methods that types may override.

## Trait objects
Box<dyn Trait> stores different types behind one interface and chooses the method at run time (dynamic dispatch). Generics are resolved at compile time and are usually faster. My agent keeps its tools as Box<dyn Tool> so one list can hold the calculator, GPA, to-do and note tools.

## Lifetimes
Lifetimes make sure a reference never outlives the data it points to. Annotations such as 'a describe how the lifetimes of references in a function signature relate to each other.
