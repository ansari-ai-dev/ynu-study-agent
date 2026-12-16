# Threads and Concurrency

## Concurrency and parallelism
Concurrency means several tasks take turns and can happen even on one core. Parallelism means tasks really run at the same time and needs several cores.

## Creating threads
thread::spawn takes a closure and starts a new thread. It returns a JoinHandle, and calling join() makes the current thread wait until the spawned thread finishes. When the main thread ends, the whole program ends, even if other threads are still running.

## move closures
A spawned thread may live longer than the variables it uses. The move keyword makes the closure take ownership of the values it captures, so nothing can be dropped while the thread still needs it.

## Message passing
std::sync::mpsc gives a channel with multiple producers and a single consumer. send returns a Result and recv blocks until a value arrives.

## Shared memory
Arc<Mutex<T>> shares data between threads. Arc is a reference-counted pointer that is safe across threads, and Mutex lets only one thread access the data at a time through lock().

## Async in my agent
The agent uses async and await with tokio, so waiting for the network does not block an operating system thread, and several tool calls can run together.
