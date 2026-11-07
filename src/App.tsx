import { useRouter } from "./router";
import "./App.css";

function App() {
  const router = useRouter();
  const page = router.getPage();

  if (!page) {
    return (
      <main className="container">
        <h1>Page not found</h1>
        <p>
          <a href="#/list">Back to apps</a>
        </p>
      </main>
    );
  }

  return page;
}

export default App;
