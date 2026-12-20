import { useState } from 'react'


import './App.css'

import { SettingsProvider } from './context/Context'
import Navbar from './components/Navbar'
import GamePage from './pages/GamePage'
import GameScreen from './game/GameScreen'
import { useSettingsSelector } from './context/Context'

import { STARTING_EMPIRES } from './assets/initials'

function App() {

  return (
    <>
      <SettingsProvider initialEmpires={STARTING_EMPIRES}>
        <AppLayout />
      </SettingsProvider>
    </>
  )
}


function AppLayout(){
    const activeMode = useSettingsSelector(state => state.activeMode);
    return (
        <>
            <div className="App">
                <Navbar />
                <main className='app-main'>
                    {activeMode === 'GAME' ? <GameScreen /> : <GamePage />}
                </main>
            </div>
        </>
    )
}


export default App
